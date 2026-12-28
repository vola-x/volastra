"""Wing sections: from the kernel's cut to a station, and what is done to
an airfoil before an engine sees it.

Responsibilities:

- ``station_from_outline``: a closed outline cut from a wing or a fin
  across its span (any start, either direction, a blunt or a sharp
  trailing edge, each surface ending at its own corner; a wing's cut at
  one y, a fin's at one z) to a ``Station``: leading edge, chord, twist,
  the airfoil at unit chord, upper surface first, and the way the span
  runs (its ``dihedral``). ``read_station`` / ``read_outline`` also say
  whether the front is a face (a raked tip's end face cut across, a
  blunt plate's front: the leading edge is then its middle), and read a
  plate's cut, its four corners, when asked.
- ``resample``: an airfoil at cosine-spaced x on both surfaces, so two
  airfoils blend point by point (``blend``) and every engine gets the
  same density of points at the leading edge.
- ``deflect``: the part of an airfoil behind a hinge turned about it
  (trailing edge down positive), as a control surface is: the surfaces
  stay single-valued in x (what overlaps at the hinge is dropped), so
  the mean line, which a lattice uses, has a clean kink at the hinge.
- ``section_angle``: a deflection about a swept hinge as the angle seen
  in a section along the flight direction (smaller by about the cosine
  of the hinge's sweep).
- ``naca4``: NACA four-digit sections, for tests and defaults.
- ``merge_outlines``: the outlines a wing and its control surfaces cut
  at one station (a hinge gap between them) as one closed outline, for
  ``station_from_outline``.
- ``simplify``: a wing's stations without those that lie on the straight
  wing between their neighbours, their sections included
  (``section_change``: a section that changes along a straight planform
  stays), and with a kink's pair of cuts made one
  (``spaced``; the kernel cuts every twentieth of the span; a straight
  tapered wing is two stations).
- For flow5's XFoil only: ``nose_angle`` and
  ``fillet_nose`` (a nose that is a corner rounded, the mean line kept),
  ``is_plate`` (a plate, which XFoil cannot take at all).

Pure Python: lists of (x, y) tuples.
"""

from __future__ import annotations

import bisect
import math
from typing import List, NamedTuple, Optional, Sequence, Tuple

from .model import Airfoil, Point2, Station, Vec3

DEFAULT_POINTS = 61  # per surface, leading edge shared: 121 in all


def naca4(code: str, points: int = DEFAULT_POINTS) -> Airfoil:
    """A NACA four-digit airfoil ("0012", "2412"), closed trailing edge."""
    if len(code) != 4 or not code.isdigit():
        raise ValueError("a NACA four-digit code, as '2412'")
    m = int(code[0]) / 100.0
    p = int(code[1]) / 10.0
    t = int(code[2:]) / 100.0

    def thickness(x: float) -> float:
        return 5 * t * (0.2969 * math.sqrt(x) - 0.1260 * x - 0.3516 * x * x + 0.2843 * x ** 3 - 0.1036 * x ** 4)

    def camber(x: float) -> Tuple[float, float]:
        if m == 0 or p == 0:
            return 0.0, 0.0
        if x < p:
            return m / (p * p) * (2 * p * x - x * x), 2 * m / (p * p) * (p - x)
        return m / ((1 - p) ** 2) * ((1 - 2 * p) + 2 * p * x - x * x), 2 * m / ((1 - p) ** 2) * (p - x)

    xs = _cosine(points)
    upper, lower = [], []
    for x in xs:
        yc, dy = camber(x)
        th = math.atan(dy)
        yt = thickness(x)
        if x >= 1.0:
            yt = 0.0
        upper.append((x - yt * math.sin(th), yc + yt * math.cos(th)))
        lower.append((x + yt * math.sin(th), yc - yt * math.cos(th)))
    return Airfoil("NACA %s" % code, _join(upper, lower))


def _cosine(n: int) -> List[float]:
    """n x positions from 0 to 1, bunched at both ends."""
    return [0.5 * (1.0 - math.cos(math.pi * i / (n - 1))) for i in range(n)]


def _join(upper: Sequence[Point2], lower: Sequence[Point2]) -> List[Point2]:
    """Selig's order from two surfaces that each run from the leading
    edge to the trailing edge."""
    return [tuple(p) for p in reversed(upper)] + [tuple(p) for p in lower[1:]]  # type: ignore[misc]


def split(airfoil: Airfoil) -> Tuple[List[Point2], List[Point2]]:
    """The upper and lower surfaces, each from the leading edge (the
    point of least x) to the trailing edge."""
    pts = airfoil.points
    i = min(range(len(pts)), key=lambda k: (pts[k][0], abs(pts[k][1])))
    upper = list(reversed(pts[: i + 1]))
    lower = list(pts[i:])
    if _mean_y(upper) < _mean_y(lower):
        upper, lower = lower, upper
    return upper, lower


def _mean_y(surface: Sequence[Point2]) -> float:
    return sum(p[1] for p in surface) / max(1, len(surface))


def _interp_surface(surface: Sequence[Point2], x: float) -> float:
    """y on a surface at x (linear between its points, held at the ends).
    The surface must run with x non-decreasing."""
    xs = [p[0] for p in surface]
    if x <= xs[0]:
        return surface[0][1]
    if x >= xs[-1]:
        return surface[-1][1]
    j = bisect.bisect_right(xs, x)
    x0, y0 = surface[j - 1]
    x1, y1 = surface[j]
    if x1 - x0 < 1e-15:
        return y1
    return y0 + (y1 - y0) * (x - x0) / (x1 - x0)


def _monotonic(surface: Sequence[Point2]) -> List[Point2]:
    """Drop points that step back in x (a surface is a function of x)."""
    out: List[Point2] = []
    for p in surface:
        if not out or p[0] > out[-1][0] + 1e-12:
            out.append(p)
    return out


def resample(airfoil: Airfoil, points: int = DEFAULT_POINTS, name: str = "") -> Airfoil:
    """The airfoil at ``points`` cosine-spaced x on each surface."""
    upper, lower = split(airfoil)
    upper, lower = _monotonic(upper), _monotonic(lower)
    xs = _cosine(points)
    x0 = min(upper[0][0], lower[0][0])
    x1 = max(upper[-1][0], lower[-1][0])
    span = x1 - x0
    ups = [(x0 + x * span, _interp_surface(upper, x0 + x * span)) for x in xs]
    los = [(x0 + x * span, _interp_surface(lower, x0 + x * span)) for x in xs]
    # one shared leading edge point
    le = (ups[0][0], 0.5 * (ups[0][1] + los[0][1]))
    ups[0] = le
    los[0] = le
    return Airfoil(name or airfoil.name, _join(ups, los))


def blend(a: Airfoil, b: Airfoil, t: float, name: str = "") -> Airfoil:
    """``a`` at t = 0 to ``b`` at t = 1, point by point (both resampled)."""
    if t <= 0.0:
        return Airfoil(name or a.name, list(a.points))
    if t >= 1.0:
        return Airfoil(name or b.name, list(b.points))
    ra, rb = resample(a), resample(b)
    pts = [(pa[0] + t * (pb[0] - pa[0]), pa[1] + t * (pb[1] - pa[1])) for pa, pb in zip(ra.points, rb.points)]
    return Airfoil(name or "%s-%s" % (a.name, b.name), pts)


def camber_line(airfoil: Airfoil, x: float) -> float:
    upper, lower = split(airfoil)
    upper, lower = _monotonic(upper), _monotonic(lower)
    return 0.5 * (_interp_surface(upper, x) + _interp_surface(lower, x))


def thickness(airfoil: Airfoil) -> float:
    """Greatest thickness, in chords."""
    upper, lower = split(airfoil)
    upper, lower = _monotonic(upper), _monotonic(lower)
    return max(_interp_surface(upper, x) - _interp_surface(lower, x) for x in _cosine(81))


def deflect(airfoil: Airfoil, hinge: Point2, angle: float, name: str = "") -> Airfoil:
    """The airfoil with everything behind ``hinge`` (x, y in chords)
    turned by ``angle`` degrees about it, trailing edge down positive.

    The turned part's points that would fold back past the fixed part
    (on the side that closes up) are dropped, and each surface is kept a
    function of x, as a real surface with a sealed gap looks. With angle
    0 the airfoil comes back unchanged.
    """
    if abs(angle) < 1e-9:
        return Airfoil(name or airfoil.name, list(airfoil.points))
    hx, hy = hinge
    a = math.radians(angle)
    ca, sa = math.cos(a), math.sin(a)

    def turn(p: Point2) -> Point2:
        dx, dy = p[0] - hx, p[1] - hy
        # trailing edge down: clockwise in (x right, y up)
        return (hx + dx * ca + dy * sa, hy - dx * sa + dy * ca)

    upper, lower = split(resample(airfoil, 101))
    new = []
    for surface in (upper, lower):
        fixed = [p for p in surface if p[0] <= hx]
        moved = [turn(p) for p in surface if p[0] > hx]
        # what folds back over the fixed part is dropped
        last = fixed[-1][0] if fixed else 0.0
        moved = [p for p in moved if p[0] > last + 1e-9]
        new.append(_monotonic(fixed + moved))
    return Airfoil(name or "%s %+.1f" % (airfoil.name, angle), _join(new[0], new[1]))


def section_angle(angle: float, hinge: Tuple[Vec3, Vec3]) -> float:
    """A deflection of ``angle`` degrees about the hinge axis, as seen in
    a section along x (the flight direction): a swept hinge turns the
    chord less than its own angle. Exact for a rotation about an axis in
    the x-y plane: tan(ds) = cos(L) sin(d) / (sin(L)^2 + cos(L)^2 cos(d)),
    L the hinge's sweep."""
    (ax, ay, _), (bx, by, _) = hinge
    hx, hy = bx - ax, by - ay
    n = math.hypot(hx, hy)
    if n < 1e-12:
        return angle
    cos_l = abs(hy) / n
    sin_l2 = 1.0 - cos_l * cos_l
    d = math.radians(angle)
    return math.degrees(math.atan2(cos_l * math.sin(d), sin_l2 + cos_l * cos_l * math.cos(d)))


def _dot(a: Sequence[float], b: Sequence[float]) -> float:
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def hinge_at(hinge: Tuple[Vec3, Vec3], station: Station) -> Point2:
    """Where the hinge axis crosses a station's plane (across its span:
    y = its y on a wing), in that section's chords: x from the leading
    edge along the chord, y up from the chord line."""
    a, b = hinge
    span = station.span_direction
    le = station.leading_edge
    run = _dot([bb - aa for aa, bb in zip(a, b)], span)
    if abs(run) < 1e-12:
        raise ValueError("the hinge does not cross the span")
    s = _dot([l - aa for aa, l in zip(a, le)], span) / run
    p = [aa + s * (bb - aa) for aa, bb in zip(a, b)]
    d = [pp - l for pp, l in zip(p, le)]
    return (_dot(d, station.chord_direction) / station.chord, _dot(d, station.up) / station.chord)


def airfoil_from_outline(
    points: Sequence[Point2], name: str = "section", plates: bool = False
) -> Tuple[Point2, float, float, Airfoil]:
    """A closed section outline in its own plane (x back, y up; any start,
    either direction; repeated end point or not) to (leading edge,
    chord, twist in degrees nose up, the airfoil at unit chord).
    ``read_outline`` says more (a face at the front); ``plates``: read a
    plate's cut too (its corners only)."""
    got = read_outline(points, name, plates)
    return got.leading_edge, got.chord, got.twist, got.airfoil


# An outline with fewer points than this is too coarse to read: a sliver,
# or a flat plate's cut (its four corners), which ``read_outline`` reads
# only when asked (``plates``, a fin's cut).
MIN_POINTS = 8
# A plate's cut is filled in along its straight edges to this share of
# its size between points, so its ends and its width can be found.
PLATE_STEP = 0.01
# A face at the front of a cut (a blunt plate's, or a raked tip's end
# face cut across): a straight run of edges from the point farthest
# from the trailing edge, steeper than this (the cosine of its angle to
# the chord: about 81 degrees or more; a knife-edged nose's top rises at
# 50 to 80) and longer than FACE_LENGTH of the chord. The leading edge is
# then its middle, not a corner of it.
FACE_STEEP = 0.15
FACE_LENGTH = 0.005
# The trailing edge: the outline within this share of the chord of its
# end (``read_outline``, ``merge_outlines``).
TE_BAND = 0.002
# ... the outline filled in to this share of it first when its own
# points there span less than TE_SIDES of what it then spans: a side is
# missing (``read_outline``).
TE_STEP = 0.0005
TE_SIDES = 0.9
# A recess in the skin cut across (a servo bay, a hatch's pocket): the
# outline goes down a wall, along the floor and up another wall, and
# XFoil never settles on a section with the floor for its surface, so
# flow5 dropped every angle and the report came out empty. The air flows over the skin: a surface is read
# bridged across a wall in steeper than RECESS_STEEP (dy/dx, 45 degrees),
# RECESS_DEPTH of the chord deep or more, and the first wall out after it
# that climbs back at least half as far, both between RECESS_FROM and
# RECESS_TO of the chord (a nose and a blunt end are steep too); the
# bridge is smooth, with the skin's slope either side over RECESS_RUN.
# A detail standing out of the skin the same way (a control horn's mount
# on an elevon: walls up and back down) is cut off alike: a strip's
# section stands for the span either side of it, so a horn cut across
# was a fin along the whole strip, and XFoil settled on no angle there
# either (the same real aircraft once its bay was bridged).
RECESS_STEEP = 1.0
RECESS_DEPTH = 0.005
RECESS_FROM = 0.03
RECESS_TO = 0.97
RECESS_RUN = 0.03


class OutlineRead(NamedTuple):
    """What ``read_outline`` found: the leading edge (in the outline's
    plane), the chord, the twist (degrees, nose up), the airfoil at unit
    chord, the height of a face at the front (in chords; 0 for a pointed
    or a round nose), the recesses bridged (``bridge_recesses``: the
    side, "upper" or "lower", and where it runs, in chords) and the bumps
    cut off (``bridge_bumps``, the same)."""

    leading_edge: Point2
    chord: float
    twist: float
    airfoil: Airfoil
    face: float = 0.0
    recesses: Tuple[Tuple[str, float, float], ...] = ()
    bumps: Tuple[Tuple[str, float, float], ...] = ()


def _skin_slope(pts: Sequence[Tuple[float, float]], k: int, way: int) -> float:
    """The skin's slope (dh/dx) at ``pts[k]`` from the points ``way``
    (-1 before, +1 after) over ``RECESS_RUN`` of the chord."""
    m = k
    while 0 <= m + way < len(pts) and abs(pts[m + way][0] - pts[k][0]) < RECESS_RUN:
        m += way
    dx = pts[k][0] - pts[m][0]
    return (pts[k][1] - pts[m][1]) / dx if abs(dx) > 1e-9 else 0.0


def bridge_recesses(surface: Sequence[Point2], side: float = 1.0) -> Tuple[List[Point2], List[Tuple[float, float]]]:
    """A surface from the leading edge to the trailing edge (unit chord;
    ``side`` +1 for the upper, -1 for the lower) bridged across the
    recesses cut into it (``RECESS_STEEP``): the surface, and where each
    bridge runs (x from, x to)."""
    h = [(p[0], side * p[1]) for p in surface]  # outward is up

    def steep_in(k: int) -> bool:
        (ax, ah), (bx, bh) = h[k], h[k + 1]
        return bh < ah and ah - bh > RECESS_STEEP * abs(bx - ax)

    def steep_out(k: int) -> bool:
        (ax, ah), (bx, bh) = h[k], h[k + 1]
        return bh > ah and bh - ah > RECESS_STEEP * abs(bx - ax)

    found: List[Tuple[float, float]] = []
    i = 0
    while i < len(h) - 1:
        if not (RECESS_FROM <= h[i][0] <= RECESS_TO and steep_in(i)):
            i += 1
            continue
        j = i + 1
        while j < len(h) - 1 and steep_in(j):
            j += 1
        depth = h[i][1] - h[j][1]
        if depth < RECESS_DEPTH:
            i = j
            continue
        # the wall out: the first steep climb after the floor that ends at
        # least half the depth above it
        k = None
        m = j
        while m < len(h) - 1 and h[m][0] <= RECESS_TO:
            if steep_out(m):
                e = m + 1
                while e < len(h) - 1 and steep_out(e):
                    e += 1
                if h[e][1] - h[j][1] >= 0.5 * depth and h[e][0] <= RECESS_TO:
                    k = e
                    break
                m = e
            else:
                m += 1
        if k is None:
            i = j  # a step down, not a recess
            continue
        (xa, ha), (xb, hb) = h[i], h[k]
        if xb - xa <= 1e-9:
            i = k
            continue
        sa, sb = _skin_slope(h, i, -1), _skin_slope(h, k, 1)
        n = max(2, int(math.ceil((xb - xa) / 0.005)))
        bridge = []
        for q in range(1, n):
            t = q / n
            t2, t3 = t * t, t * t * t
            y = ((2 * t3 - 3 * t2 + 1) * ha + (t3 - 2 * t2 + t) * (xb - xa) * sa
                 + (-2 * t3 + 3 * t2) * hb + (t3 - t2) * (xb - xa) * sb)
            bridge.append((xa + t * (xb - xa), y))
        h = h[: i + 1] + bridge + h[k:]
        found.append((xa, xb))
        i += len(bridge) + 1
    return [(x, side * y) for x, y in h], found


def bridge_bumps(surface: Sequence[Point2], side: float = 1.0) -> Tuple[List[Point2], List[Tuple[float, float]]]:
    """``bridge_recesses`` the other way: the details standing out of a
    surface (a horn's mount: a steep wall up, a steep wall back down)
    cut off, the skin run smoothly under them; where each runs."""
    return bridge_recesses(surface, -side)


def _densify(pts: Sequence[Point2], step: float) -> List[Point2]:
    """A closed outline with points added along each edge, none longer
    than ``step``: a plate's cut is its corners only."""
    out: List[Point2] = []
    n = len(pts)
    for k in range(n):
        a, b = pts[k], pts[(k + 1) % n]
        out.append(a)
        m = int(math.ceil(math.dist(a, b) / step)) if step > 0 else 1
        for j in range(1, m):
            t = j / m
            out.append((a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])))
    return out


def _front_face(pts: Sequence[Point2], k_far: int, te: Point2) -> Optional[Tuple[int, int]]:
    """The straight face at the front of an outline, when there is one:
    from the point farthest from the trailing edge (``k_far``), the run
    of edges steeper than ``FACE_STEEP`` to the chord either way round
    (one edge, or a plate's filled in). The indices of its two ends (the
    first going forward round the outline from ``k_far``, the second
    going back), or None when the nose is pointed or round (its edges
    lean back along the chord)."""
    far = pts[k_far]
    length = math.dist(far, te)
    if length <= 0.0:
        return None
    vx, vy = (far[0] - te[0]) / length, (far[1] - te[1]) / length
    n = len(pts)
    ends = []
    for step in (1, -1):
        k = k_far
        for _ in range(n - 1):
            a, b = pts[k], pts[(k + step) % n]
            d = math.dist(a, b)
            if d < 1e-15 or abs((b[0] - a[0]) * vx + (b[1] - a[1]) * vy) > FACE_STEEP * d:
                break
            k = (k + step) % n
        ends.append(k)
    if math.dist(pts[ends[0]], pts[ends[1]]) < FACE_LENGTH * length:
        return None
    return ends[0], ends[1]


def read_outline(points: Sequence[Point2], name: str = "section", plates: bool = False) -> OutlineRead:
    """A closed section outline in its own plane (x back, y up; any start,
    either direction; repeated end point or not), read as a section.

    The trailing edge is the middle of the outline's thin end (blunt or
    sharp); the leading edge the point farthest from it, or the middle
    of a straight face there (a blunt plate's front, a raked tip's end
    face cut across: ``_front_face``; a corner of it would twist the
    section by half its height over the chord). When both ends are about
    as thick (a plate), the leading edge is the one ahead (least x).
    ``plates``: an outline of too few points to read (a plate's four
    corners) is filled in along its edges first; else it is a sliver
    and refused (ValueError)."""
    pts = [tuple(map(float, p)) for p in points]
    if len(pts) > 2 and math.dist(pts[0], pts[-1]) < 1e-12:
        pts = pts[:-1]
    if len(pts) < MIN_POINTS and plates and len(pts) >= 3:
        xs, ys = [p[0] for p in pts], [p[1] for p in pts]
        size = math.hypot(max(xs) - min(xs), max(ys) - min(ys))
        pts = _densify(pts, PLATE_STEP * size)
    if len(pts) < MIN_POINTS:
        raise ValueError("a section outline needs more points")
    # the outline's two ends along its length: the farthest pair, from
    # the point farthest from the centroid
    cx = sum(p[0] for p in pts) / len(pts)
    cy = sum(p[1] for p in pts) / len(pts)
    i = max(range(len(pts)), key=lambda k: (pts[k][0] - cx) ** 2 + (pts[k][1] - cy) ** 2)
    j = max(range(len(pts)), key=lambda k: math.dist(pts[k], pts[i]))
    a, b = pts[i], pts[j]
    # which end is the trailing edge: the thinner one
    ux, uy = b[0] - a[0], b[1] - a[1]
    length = math.hypot(ux, uy)
    ux, uy = ux / length, uy / length

    def width_near(frac: float) -> float:
        lo, hi = float("inf"), -float("inf")
        for p in pts:
            s = ((p[0] - a[0]) * ux + (p[1] - a[1]) * uy) / length
            if abs(s - frac) < 0.03:
                n = (p[0] - a[0]) * -uy + (p[1] - a[1]) * ux
                lo, hi = min(lo, n), max(hi, n)
        return hi - lo if hi >= lo else 0.0

    front, back = width_near(0.04), width_near(0.96)
    if front > 0.0 and abs(front - back) <= 0.2 * max(front, back):
        # as thick at both ends (a plate): the leading edge is the one ahead
        swap = a[0] > b[0]
    else:
        swap = front < back
    if (b[0] if swap else a[0]) > (a[0] if swap else b[0]) + 0.5 * length:
        # the thin end ahead (a plate's filleted foot): x runs back, so the
        # leading edge is the end ahead whatever its shape
        swap = not swap
    if swap:
        a, b = b, a  # a is the leading edge, b the trailing edge
        ux, uy = -ux, -uy
    # the trailing edge: the middle of the points at its end
    # its corners (`top`, `bottom`) and how far back it is from the
    # outline's own points; how high (what sets the twist) from them too,
    # unless they miss a side of it: then from the outline filled in, as
    # dense points would read it (a tip's last cut, a sliver
    # of few points, its band one corner, read askew)

    def along(p):
        return (p[0] - a[0]) * ux + (p[1] - a[1]) * uy

    def across(p):
        return (p[0] - a[0]) * -uy + (p[1] - a[1]) * ux

    def ends(points):
        near = [(across(p), p) for p in points if along(p) > length * (1 - TE_BAND)]
        return max(near)[1], min(near)[1]

    top, bottom = ends(pts)
    hi, lo = ends(_densify(pts, TE_STEP * length))
    if across(top) - across(bottom) >= TE_SIDES * (across(hi) - across(lo)):
        hi, lo = top, bottom
    back = 0.5 * (along(top) + along(bottom))
    up = 0.5 * (across(hi) + across(lo))
    te = (a[0] + back * ux - up * uy, a[1] + back * uy + up * ux)
    # the leading edge: farthest from the trailing edge, or the middle of
    # a face there (put into the outline, where its two halves meet)
    k_far = max(range(len(pts)), key=lambda k: math.dist(pts[k], te))
    le = pts[k_far]
    face = _front_face(pts, k_far, te)
    face_height = 0.0
    if face is not None:
        p0, p1 = pts[face[0]], pts[face[1]]
        le = (0.5 * (p0[0] + p1[0]), 0.5 * (p0[1] + p1[1]))
        face_height = math.dist(p0, p1)
        # the face runs from face[1] forward round to face[0]: the middle
        # goes after the point of that run nearest to it along the face
        run = [face[1]]
        while run[-1] != face[0]:
            run.append((run[-1] + 1) % len(pts))
        half = 0.5 * face_height
        at = min(run[:-1], key=lambda r: abs(math.dist(pts[r], p1) - half) if math.dist(pts[r], p1) <= half else 1e9)
        pts.insert(at + 1, le)
        on_face = set(r + 1 if r > at else r for r in run) | {at + 1}
    chord = math.dist(le, te)
    cx_, cy_ = (te[0] - le[0]) / chord, (te[1] - le[1]) / chord
    twist = math.degrees(math.atan2(-cy_, cx_))
    local = [
        (((p[0] - le[0]) * cx_ + (p[1] - le[1]) * cy_) / chord, ((p[0] - le[0]) * -cy_ + (p[1] - le[1]) * cx_) / chord)
        for p in pts
    ]
    # Selig's order: start at the trailing edge, go over the upper side
    if face is not None:
        # the face square to the chord through its middle: none of it ahead
        local = [(max(0.0, p[0]), p[1]) if k in on_face else p for k, p in enumerate(local)]
        k_le = at + 1
    else:
        k_le = min(range(len(local)), key=lambda k: local[k][0])
    n = len(local)
    forward = [local[(k_le + s) % n] for s in range(n)]  # from the LE one way round
    backward = [local[(k_le - s) % n] for s in range(n)]

    # a blunt trailing edge's two corners: each surface ends at its own,
    # so the face between them (slanted, one corner a little further back)
    # is in neither: read up to the furthest point, the lower surface came
    # back up the face to the upper corner, and the section's first and
    # last points were the same, a hook XFoil never settled on
    corners = {pts.index(top), pts.index(bottom)}

    def half_of(seq, ks):
        # from the LE to the TE: up to its first corner, else the point of
        # greatest x
        for m, k in enumerate(ks):
            if k in corners and m > 0:
                return seq[: m + 1]
        m = max(range(len(seq)), key=lambda k: seq[k][0])
        return seq[: m + 1]

    s1 = half_of(forward, [(k_le + q) % n for q in range(n)])
    s2 = half_of(backward, [(k_le - q) % n for q in range(n)])
    upper, lower = (s1, s2) if _mean_y(s1) >= _mean_y(s2) else (s2, s1)
    upper, over = bridge_recesses(upper, 1.0)
    lower, under = bridge_recesses(lower, -1.0)
    upper, up = bridge_bumps(upper, 1.0)
    lower, down = bridge_bumps(lower, -1.0)
    recesses = tuple([("upper", a, b) for a, b in over] + [("lower", a, b) for a, b in under])
    bumps = tuple([("upper", a, b) for a, b in up] + [("lower", a, b) for a, b in down])
    foil = resample(Airfoil(name, _join(upper, lower)), DEFAULT_POINTS, name)
    return OutlineRead(le, chord, twist, foil, face_height / chord, recesses, bumps)


def dihedral_of(span: Sequence[float]) -> float:
    """A span direction (aircraft axes; its x, along the flight, is
    dropped: sections are cut along the flight direction) as a station's
    ``dihedral``, degrees from +y towards +z."""
    if math.hypot(span[1], span[2]) < 1e-12:
        raise ValueError("a span runs across the flight direction, not along it")
    return math.degrees(math.atan2(span[2], span[1]))


def station_from_outline(
    points: Sequence[Vec3], name: str = "section", span: Optional[Sequence[float]] = None, plates: bool = False
) -> Station:
    """A section cut across a wing's or a fin's span (points in aircraft
    axes, in one plane that holds the flight direction) to a ``Station``.

    ``span``: the way the span runs there, the cut plane's normal (as
    the kernel cuts a body: ``part.sections``' span direction, turned to
    aircraft axes); a wing's +y when not given. A fin running up is cut
    with ``span`` (0, 0, 1): its upper side is then the one to -y (x
    cross the span; ``Station``), inboard on the right half. ``plates``:
    a plate's cut (its corners only) is read too (``read_outline``)."""
    return read_station(points, name, span, plates)[0]


def read_station(
    points: Sequence[Vec3], name: str = "section", span: Optional[Sequence[float]] = None, plates: bool = False
) -> Tuple[Station, OutlineRead]:
    """``station_from_outline``, and what ``read_outline`` found besides:
    the height of a face at the section's front, in chords
    (``OutlineRead.face``: a raked tip's end face cut across, a blunt
    plate's front; 0 for a pointed or round nose), the recesses bridged
    (``OutlineRead.recesses``)."""
    dihedral = dihedral_of(span) if span is not None else 0.0
    probe = Station((0.0, 0.0, 0.0), 1.0, 0.0, Airfoil("", []), dihedral)
    across, normal = probe.span_direction, probe.normal
    offsets = [_dot(p, across) for p in points]
    level = sum(offsets) / len(offsets)
    length = max(p[0] for p in points) - min(p[0] for p in points)
    if max(offsets) - min(offsets) > 1e-3 * length:
        raise ValueError(
            "a section is cut in one plane across the span (along the flight direction): %s"
            % ("at one y" if span is None else "across %s" % (tuple(round(v, 3) for v in span),))
        )
    got = read_outline([(p[0], _dot(p, normal)) for p in points], name, plates)
    le2 = got.leading_edge
    le = (le2[0], level * across[1] + le2[1] * normal[1], level * across[2] + le2[1] * normal[2])
    return Station(le, got.chord, got.twist, got.airfoil, dihedral), got


def section_points(station: Station) -> List[Vec3]:
    """The station's outline in aircraft axes (the inverse of
    ``station_from_outline``)."""
    return [station.point(u, v) for u, v in station.airfoil.points]


# ------------------------------------------------- outlines cut by the kernel


def _crossings(outline: Sequence[Point2], x: float) -> List[float]:
    """Where a closed outline (x, z) crosses the line at ``x``."""
    out = []
    n = len(outline)
    for i in range(n):
        (ax, az), (bx, bz) = outline[i], outline[(i + 1) % n]
        lo, hi = (ax, bx) if ax <= bx else (bx, ax)
        if lo <= x <= hi:
            if hi - lo < 1e-15:
                out.extend((az, bz))
            else:
                out.append(az + (bz - az) * (x - ax) / (bx - ax))
    return out


def _fill(values: List[Optional[float]], xs: Sequence[float]) -> List[float]:
    """Gaps (None) straight between the values either side of them."""
    known = [i for i, v in enumerate(values) if v is not None]
    out = list(values)
    for i, v in enumerate(values):
        if v is not None:
            continue
        before = max((k for k in known if k < i), default=None)
        after = min((k for k in known if k > i), default=None)
        if before is None or after is None:
            out[i] = values[after if before is None else before]
        else:
            t = (xs[i] - xs[before]) / (xs[after] - xs[before])
            out[i] = values[before] + t * (values[after] - values[before])  # type: ignore[operator]
    return out  # type: ignore[return-value]


def merge_outlines(outlines: Sequence[Sequence[Vec3]], points: int = 2 * DEFAULT_POINTS) -> List[Vec3]:
    """Closed outlines cut at one station (aircraft axes, all at about the
    same y) as one: a wing's section and its elevon's behind a hinge gap,
    or a slat's ahead of it. Its upper surface is the highest of theirs
    at each x, its lower the lowest, straight across the gaps; returned
    from the trailing edge over the top and back along the bottom
    (Selig's order), ``points`` x positions bunched at the leading edge
    (not at the trailing edge: ``airfoil_from_outline`` takes its end
    from the points within 0.2% of the chord of it, and points that close
    on a sharp edge would pull it forward). One outline comes back as it
    is."""
    if len(outlines) == 1:
        return [tuple(p) for p in outlines[0]]  # type: ignore[misc]
    if not outlines:
        raise ValueError("no outlines to merge")
    every = [p for o in outlines for p in o]
    y = sum(p[1] for p in every) / len(every)
    flat = [[(p[0], p[2]) for p in o] for o in outlines]
    x0 = min(p[0] for p in every)
    x1 = max(p[0] for p in every)
    xs = [x0 + (x1 - x0) * (1.0 - math.cos(0.5 * math.pi * i / (points - 1))) for i in range(points)]
    ups: List[Optional[float]] = []
    los: List[Optional[float]] = []
    for i, x in enumerate(xs):
        zs = [z for o in flat for z in _crossings(o, x)]
        if i == points - 1:
            # the trailing edge: every point within TE_BAND of the end, so
            # a blunt one's two corners count however little its face
            # leans (a crossing at the very end found the hindmost only,
            # and the section came out twisted by half its thickness over
            # the chord)
            zs += [z for o in flat for px, z in o if px >= x1 - TE_BAND * (x1 - x0)]
        ups.append(max(zs) if zs else None)
        los.append(min(zs) if zs else None)
    up = _fill(ups, xs)
    lo = _fill(los, xs)
    upper = [(x, y, z) for x, z in zip(xs, up)]
    lower = [(x, y, z) for x, z in zip(xs, lo)]
    # the leading edge once; a blunt trailing edge's two corners
    return list(reversed(upper)) + lower[1:]


def _straight_between(a: Station, b: Station, s: Station) -> Station:
    """The station at ``s``'s place along the span (a wing's y, a fin's
    height: ``a``'s span direction) on the straight wing from ``a`` to
    ``b``."""
    d = a.span_direction
    ya, yb, ys = (_dot(st.leading_edge, d) for st in (a, b, s))
    t = (ys - ya) / (yb - ya) if abs(yb - ya) > 1e-15 else 0.0
    le = tuple(pa + t * (pb - pa) for pa, pb in zip(a.leading_edge, b.leading_edge))
    return Station(  # type: ignore[arg-type]
        le, a.chord + t * (b.chord - a.chord), a.twist + t * (b.twist - a.twist), s.airfoil, s.dihedral
    )


# A station whose section differs from what the engines would blend
# there from the stations kept either side of it stays, whatever the
# planform does: its greatest thickness by more
# than SECTION_THICKNESS of the chord, or its mean line anywhere from 5%
# to 95% of the chord by more than SECTION_CAMBER (the moment at zero
# lift hangs on the camber, the reflex near the trailing edge most).
# A loft's sections cut between its own blend within a few hundredths of
# a percent (the showcase's); a sheet wing thinner halfway out than at
# its root and tip, on a straight planform, keeps the stations between,
# which moved its moment at zero lift by 40%.
SECTION_THICKNESS = 0.0025
SECTION_CAMBER = 0.001
_SECTION_XS = [0.05 * k for k in range(1, 20)]


def _shape(foil: Airfoil) -> Tuple[float, List[float]]:
    """A section's greatest thickness and its mean line at ``_SECTION_XS``
    (in chords), what ``simplify`` compares."""
    upper, lower = split(foil)
    upper, lower = _monotonic(upper), _monotonic(lower)
    thick = max(_interp_surface(upper, x) - _interp_surface(lower, x) for x in _cosine(81))
    mean = [0.5 * (_interp_surface(upper, x) + _interp_surface(lower, x)) for x in _SECTION_XS]
    return thick, mean


def section_change(a: Airfoil, b: Airfoil) -> Tuple[float, float]:
    """How far section ``b`` is from ``a``: (the difference of their
    greatest thickness, the largest difference of their mean lines from
    5% to 95% of the chord), in chords."""
    ta, ma = _shape(a)
    tb, mb = _shape(b)
    return abs(ta - tb), max(abs(p - q) for p, q in zip(ma, mb))


# Stations closer than this share of the span they run along, or than
# MIN_GAP_CHORD of their chord, are one: the kernel cuts either side of
# each kink 0.05% of its extent apart, and a strip that narrow beside its
# chord (a winglet's root: 0.2 mm against 90) blew the built-in lattice's
# lift up to 1e8. Its own cuts are 5% of the extent
# apart (a winglet's 5.4 mm, 5% of its chord; a plate fin's corner 4.9 mm,
# 3.6%).
MIN_GAP = 0.01
MIN_GAP_CHORD = 0.02


def simplify(
    stations: Sequence[Station],
    tolerance: float = 0.002,
    twist: float = 0.1,
    thickness_tolerance: float = SECTION_THICKNESS,
    camber_tolerance: float = SECTION_CAMBER,
    gap: float = MIN_GAP,
) -> List[Station]:
    """``stations`` (along the span) without the ones that lie on the
    straight wing between those kept either side of them: leading edge
    and chord within ``tolerance`` of the largest chord, twist within
    ``twist`` degrees, and the section within ``thickness_tolerance``
    and ``camber_tolerance`` (in chords) of the two kept sections
    blended there (``section_change``), as the engines blend them; and
    without one of any two closer than ``gap`` of their span (a kink's
    pair of cuts: ``spaced``). The first and last stay."""
    return spaced(_simplified(stations, tolerance, twist, thickness_tolerance, camber_tolerance), gap)


def spaced(stations: Sequence[Station], gap: float = MIN_GAP) -> List[Station]:
    """``stations`` (along the span) without those closer than ``gap`` of
    the span they run along (across the flight), or than
    ``MIN_GAP_CHORD`` of their chord, to the one kept before them; the
    first and last stay (the one before the last goes instead). A kink's
    pair of cuts becomes one station."""
    out = list(stations)
    if len(out) <= 2:
        return out

    def across(a: Station, b: Station) -> float:
        return math.hypot(b.leading_edge[1] - a.leading_edge[1], b.leading_edge[2] - a.leading_edge[2])

    least = gap * sum(across(a, b) for a, b in zip(out, out[1:]))

    def apart(a: Station, b: Station) -> bool:
        d = across(a, b)
        return d >= least and d >= MIN_GAP_CHORD * 0.5 * (a.chord + b.chord)

    kept = [out[0]]
    for st in out[1:-1]:
        if apart(kept[-1], st):
            kept.append(st)
    if len(kept) > 1 and not apart(kept[-1], out[-1]):
        kept.pop()
    return kept + [out[-1]]


def _simplified(
    stations: Sequence[Station], tolerance: float, twist: float, thickness_tolerance: float, camber_tolerance: float
) -> List[Station]:
    if len(stations) <= 2:
        return list(stations)
    scale = max(s.chord for s in stations) * tolerance
    ys = [_dot(s.leading_edge, stations[0].span_direction) for s in stations]
    kept = [stations[0]]
    i = 0
    while i < len(stations) - 1:
        # the farthest station j such that every one between lies on the
        # straight wing from i to j
        j = i + 1
        while j + 1 < len(stations):
            ok = True
            a, b = stations[i], stations[j + 1]
            for k in range(i + 1, j + 1):
                s = stations[k]
                line = _straight_between(a, b, s)
                if (math.dist(line.leading_edge, s.leading_edge) > scale or abs(line.chord - s.chord) > scale
                        or abs(line.twist - s.twist) > twist):
                    ok = False
                    break
                if a.airfoil.points != b.airfoil.points or s.airfoil.points != a.airfoil.points:
                    t = (ys[k] - ys[i]) / (ys[j + 1] - ys[i]) if abs(ys[j + 1] - ys[i]) > 1e-15 else 0.0
                    dt, dc = section_change(blend(a.airfoil, b.airfoil, t), s.airfoil)
                    if dt > thickness_tolerance or dc > camber_tolerance:
                        ok = False
                        break
            if not ok:
                break
            j += 1
        kept.append(stations[j])
        i = j
    return kept


# ----------------------------------------- sections XFoil can settle (flow5)
#
# flow5 runs XFoil on every strip of the wing and drops a whole angle when
# one strip does not converge. What follows changes a
# section for XFoil only, in the working copy flow5 gets: its mean line,
# which the lattices and AVL take (and flow5's own lattice), stays.

# A nose whose surfaces meet at less than this angle (degrees, seen from
# the leading edge to the points at NOSE_PROBE of the chord) is a corner:
# a sheet wing's curved top meeting its flat bottom meets at 50 to 80.
# Round noses meet at 120 or more there (a NACA 0006's 110).
CORNER_ANGLE = 90.0
NOSE_PROBE = 0.002
# The fillet's radius, in chords: what a built wing's skin bent round a
# leading-edge strip has, and what XFoil settled on.
NOSE_RADIUS = 0.01
# A section thinner than this (in chords) and about as thick at
# PLATE_PROBE of the chord as at its thickest (PLATE_FULL of it) is a
# plate, whose square edges XFoil cannot settle on.
PLATE_THICKNESS = 0.05
PLATE_PROBE = 0.02
PLATE_FULL = 0.7


def _surfaces(foil: Airfoil) -> Tuple[List[Point2], List[Point2]]:
    upper, lower = split(foil)
    return _monotonic(upper), _monotonic(lower)


def nose_angle(foil: Airfoil, probe: float = NOSE_PROBE) -> float:
    """The angle (degrees) the upper and lower surfaces make at the
    leading edge, seen from it to their points ``probe`` of the chord
    back: about 180 for a round nose, less for a corner."""
    upper, lower = _surfaces(foil)
    le = upper[0]
    x = le[0] + probe
    u = (probe, _interp_surface(upper, x) - le[1])
    l_ = (probe, _interp_surface(lower, x) - le[1])
    return abs(math.degrees(math.atan2(u[1], u[0]) - math.atan2(l_[1], l_[0])))


def is_plate(foil: Airfoil) -> bool:
    """A flat plate's section: thin (``PLATE_THICKNESS``) and nearly as
    thick near its nose as at its thickest (a square front)."""
    upper, lower = _surfaces(foil)
    x0 = upper[0][0]
    t = thickness(foil)
    near = _interp_surface(upper, x0 + PLATE_PROBE) - _interp_surface(lower, x0 + PLATE_PROBE)
    return t <= PLATE_THICKNESS and near >= PLATE_FULL * t


def _closest(polyline: Sequence[Point2], c: Point2) -> Tuple[float, Point2]:
    best = (float("inf"), polyline[0])
    for (x0, y0), (x1, y1) in zip(polyline, polyline[1:]):
        dx, dy = x1 - x0, y1 - y0
        n = dx * dx + dy * dy
        t = 0.0 if n == 0.0 else max(0.0, min(1.0, ((c[0] - x0) * dx + (c[1] - y0) * dy) / n))
        p = (x0 + t * dx, y0 + t * dy)
        d = math.dist(p, c)
        if d < best[0]:
            best = (d, p)
    return best


def fillet_nose(foil: Airfoil, radius: float = NOSE_RADIUS, name: str = "") -> Airfoil:
    """The section with the corner at its nose (``nose_angle``) rounded by
    a circular arc of ``radius`` (chords) tangent to both surfaces, as a
    built wing's skin bent round its leading-edge strip is: XFoil does not
    settle on a corner. Behind the arc nothing
    changes (the mean line with it); within it (about a radius and a half
    of the chord) the nose is rounded and starts a little behind the
    corner."""
    upper, lower = _surfaces(foil)
    le = upper[0]
    x = le[0] + 2.0 * radius
    du = (2.0 * radius, _interp_surface(upper, x) - le[1])
    dl = (2.0 * radius, _interp_surface(lower, x) - le[1])
    nu, nl = math.hypot(*du), math.hypot(*dl)
    du, dl = (du[0] / nu, du[1] / nu), (dl[0] / nl, dl[1] / nl)
    bx, by = du[0] + dl[0], du[1] + dl[1]
    nb = math.hypot(bx, by)
    half = 0.5 * math.acos(max(-1.0, min(1.0, du[0] * dl[0] + du[1] * dl[1])))
    if nb < 1e-12 or half < 1e-6:
        return Airfoil(name or foil.name, list(foil.points))
    reach = radius / math.sin(half)
    c = (le[0] + bx / nb * reach, le[1] + by / nb * reach)
    # the centre a radius from both surfaces (Newton, numerical slopes)
    for _ in range(30):
        fu, _ = _closest(upper, c)
        fl, _ = _closest(lower, c)
        f = (fu - radius, fl - radius)
        if abs(f[0]) < 1e-10 and abs(f[1]) < 1e-10:
            break
        h = 1e-7
        j = []
        for d in ((h, 0.0), (0.0, h)):
            q = (c[0] + d[0], c[1] + d[1])
            j.append(((_closest(upper, q)[0] - radius - f[0]) / h, (_closest(lower, q)[0] - radius - f[1]) / h))
        (a, b_), (c_, d_) = (j[0][0], j[1][0]), (j[0][1], j[1][1])
        det = a * d_ - b_ * c_
        if abs(det) < 1e-12:
            break
        c = (c[0] - (d_ * f[0] - b_ * f[1]) / det, c[1] - (-c_ * f[0] + a * f[1]) / det)
    _, pu = _closest(upper, c)
    _, pl = _closest(lower, c)
    au = math.atan2(pu[1] - c[1], pu[0] - c[0])
    al = math.atan2(pl[1] - c[1], pl[0] - c[0])
    if al <= au:
        al += 2.0 * math.pi
    n = 24
    arc = [(c[0] + radius * math.cos(au + (al - au) * k / n), c[1] + radius * math.sin(au + (al - au) * k / n))
           for k in range(n + 1)]
    up = [p for p in upper if p[0] > pu[0] + 1e-9]
    lo = [p for p in lower if p[0] > pl[0] + 1e-9]
    return Airfoil(name or foil.name, list(reversed(up)) + arc + lo)

