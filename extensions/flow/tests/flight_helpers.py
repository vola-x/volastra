"""Aircraft for the flight tests: the showcase's flying wing as the part
builds it (crates/cad-kernel/src/showcase.rs), and wings with
analytic or published answers. Also whether flow5 is here."""

from __future__ import annotations

import math
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)  # extensions/flow
if ROOT not in sys.path:
    sys.path.insert(0, ROOT)

from flight.model import Aircraft, Airfoil, ControlSurface, MassProperties, Station, Wing  # noqa: E402
from flight.sections import naca4, resample  # noqa: E402

# showcase.rs: the reflexed 10% section, upper and lower Bezier curves
# from the leading edge (chord 1)
AIRFOIL_UPPER = [(0.0, 0.0), (0.0, 0.03), (0.15, 0.1022), (0.4, 0.0814), (0.7, 0.0256), (1.0, 0.00105)]
AIRFOIL_LOWER = [(0.0, 0.0), (0.0, -0.03), (0.15, -0.0501), (0.4, -0.0196), (0.7, -0.0495), (1.0, -0.00105)]
# the wing (mm, degrees; nose to -Y, span along X in the part)
WING_SPAN = 450.0
WING_ROOT = (-170.0, 320.0)
WING_TIP = 115.0
WING_SWEEP = 35.0
WING_DIHEDRAL = 3.0
ELEVON = (110.0, 410.0)
HINGE = 0.72
# the winglets (showcase.rs, winglet_sections): from the tip they curl
# 30 mm out and up to an upright section 28 mm further back (0.8 of the
# tip's chord, 0.9 as thick), then rise 75 mm more to a top 12 mm further
# out and 62 mm further back (0.45 of the chord, 0.8 as thick); their
# upper sides inboard
WINGLET_CURL = 30.0
WINGLET_RISE = 75.0
WINGLET_SECTIONS = (  # (out, back, up) from the tip's leading edge (mm), chord ratio, thickness ratio
    ((WINGLET_CURL, 28.0, WINGLET_CURL), 0.8, 0.9),
    ((WINGLET_CURL + 12.0, 90.0, WINGLET_CURL + WINGLET_RISE), 0.45, 0.8),
)


def _bezier(ctrl, t):
    n = len(ctrl) - 1
    x = y = 0.0
    for i, (cx, cy) in enumerate(ctrl):
        b = math.comb(n, i) * t ** i * (1 - t) ** (n - i)
        x += b * cx
        y += b * cy
    return x, y


def showcase_airfoil(points: int = 81) -> Airfoil:
    """The showcase's section, sampled finely along each Bezier."""
    ts = [0.5 * (1 - math.cos(math.pi * i / (points - 1))) for i in range(points)]
    upper = [_bezier(AIRFOIL_UPPER, t) for t in ts]
    lower = [_bezier(AIRFOIL_LOWER, t) for t in ts]
    foil = Airfoil("Showcase reflex 10%", list(reversed(upper)) + lower[1:])
    return resample(foil, 61, "Showcase reflex 10%")


def showcase_station(x_part_mm: float, foil: Airfoil) -> Station:
    """The wing's station at the part's x (mm), in aircraft axes (m): the
    air flows along the part's +Y, so aircraft x = part y, y = -part x."""
    s = abs(x_part_mm)
    le_y = WING_ROOT[0] + s * math.tan(math.radians(WING_SWEEP))
    le_z = s * math.tan(math.radians(WING_DIHEDRAL))
    chord = WING_ROOT[1] + (WING_TIP - WING_ROOT[1]) * s / WING_SPAN
    return Station((le_y / 1000.0, -x_part_mm / 1000.0, le_z / 1000.0), chord / 1000.0, 0.0, foil)


def _camber(foil: Airfoil, x: float) -> float:
    from flight.sections import camber_line

    return camber_line(foil, x)


def scaled(foil: Airfoil, thick: float) -> Airfoil:
    """A section ``thick`` times as thick and as cambered (showcase.rs
    scales the whole shape across the chord)."""
    return Airfoil("%s x%g" % (foil.name, thick), [(u, v * thick) for u, v in foil.points])


def showcase_winglets(foil: Airfoil) -> Wing:
    """The winglets as the kernel would cut them, across their own span
    (at one height each: dihedral 90, their upper sides inboard), joined
    to the wing's tip: the engines run them on from the tip through the
    curl (one panel, as the loft's sections have it)."""
    tip = showcase_station(-WING_SPAN, foil)
    tx, ty, tz = tip.leading_edge
    stations = []
    for (out, back, up), chord, thick in WINGLET_SECTIONS:
        le = (tx + back / 1000.0, ty + out / 1000.0, tz + up / 1000.0)
        stations.append(Station(le, tip.chord * chord, 0.0, scaled(foil, thick), 90.0))
    return Wing("Winglets", stations, True, "fin", joins="Wing")


def showcase_aircraft(
    mass: float = 0.8, cg_x: float = 0.004, inertia=(0.022, 0.008, 0.030, 0.0), winglets: bool = False
) -> Aircraft:
    """The flying wing, right half from the root to the tip (it is
    straight, so two stations), with its elevons hinged at 72% chord on
    the camber line. Mass: an 800 g foam build (the research's), the CG
    about 10% of the mean chord ahead of the wing's neutral point.
    ``winglets``: with them (``showcase_winglets``), as the part is
    built; without, the wing alone, as the quick engines took it before that changed."""
    foil = showcase_airfoil()
    wing = Wing("Wing", [showcase_station(0.0, foil), showcase_station(-WING_SPAN, foil)])
    controls = []
    for side, name in ((1.0, "Elevon R"), (-1.0, "Elevon L")):
        pts = []
        for x in ELEVON:
            st = showcase_station(-x, foil)
            lx, _, lz = st.leading_edge
            pts.append((lx + HINGE * st.chord, side * x / 1000.0, lz + _camber(foil, HINGE) * st.chord))
        controls.append(
            ControlSurface(
                name,
                "Wing",
                (pts[0], pts[1]),
                (side * ELEVON[0] / 1000.0, side * ELEVON[1] / 1000.0),
                {"pitch": 1.0, "roll": -side},
            )
        )
    wings = [wing, showcase_winglets(foil)] if winglets else [wing]
    return Aircraft("Showcase", wings, controls, [], MassProperties(mass, (cg_x, 0.0, 0.004), inertia))


def rectangular_wing(aspect: float = 6.0, chord: float = 0.2, code: str = "0012") -> Aircraft:
    foil = naca4(code)
    semi = aspect * chord / 2.0
    wing = Wing("Wing", [Station((0, 0, 0), chord, 0.0, foil), Station((0, semi, 0), chord, 0.0, foil)])
    return Aircraft("Rectangular", [wing], mass=MassProperties(1.0, (0.25 * chord, 0, 0), (0.06, 0.004, 0.064, 0)))


def elliptic_wing(aspect: float = 8.0, root: float = 0.2, stations: int = 24, code: str = "0012") -> Aircraft:
    """An elliptic planform with a straight quarter-chord line (no sweep
    there), unswept and flat: lifting-line theory's CL_a = 2 pi A/(A+2),
    lifting-surface theory a little lower (Helmbold)."""
    foil = naca4(code)
    semi = aspect * math.pi * root / 8.0  # area = pi/4 * b * c0 = b^2 / A
    out = []
    for i in range(stations):
        th = math.pi / 2 * i / (stations - 1)
        y = semi * math.sin(th)
        c = max(root * math.cos(th), 0.02 * root)
        out.append(Station((0.25 * (root - c), y, 0.0), c, 0.0, foil))
    mass = MassProperties(1.0, (0.25 * root, 0, 0), (0.06, 0.004, 0.064, 0))
    return Aircraft("Elliptic", [Wing("Wing", out)], mass=mass)


def flow5_or_none():
    from flight.flow5 import Flow5

    return Flow5.locate()


NO_FLOW5_REASON = "flow5 is not installed (flow5.tech), or CAD_FLOW5 does not point to it"


def wing_mesh(chord: float = 200.0, span: float = 800.0, code: str = "0012", points: int = 41):
    """A straight rectangular wing as the part's tessellation (mm, one
    body "Wing"): the NACA section at both ends, its surface between
    them, the ends closed. The air goes along the part's +X (chord from
    the leading edge at x = 0), the span along Y, centred; for the wind
    tunnel's tests."""
    from array import array

    from flow.geometry import PartMesh

    foil = naca4(code, points).points[:-1]  # the closed trailing edge once
    n = len(foil)
    pos = []
    for y in (-span / 2.0, span / 2.0):
        for u, v in foil:
            pos.extend((u * chord, y, v * chord))
    # the ends' centres, inside the section (a third of the chord along it)
    pos.extend((chord / 3.0, -span / 2.0, 0.0, chord / 3.0, span / 2.0, 0.0))
    c0, c1 = 2 * n, 2 * n + 1
    tris = []
    for i in range(n):
        j = (i + 1) % n
        a, b, c, d = i, j, n + j, n + i
        tris.extend((a, b, c, a, c, d))
        tris.extend((c0, b, a))
        tris.extend((c1, n + i, n + j))
    return PartMesh(array("f", pos), array("I", tris), [0] * (len(tris) // 3), ["Wing"])


def pocketed(foil: Airfoil, pockets=(), points: int = 201):
    """``foil`` as a closed outline cut across (unit chord, Selig's order,
    dense as the kernel's cut), with ``pockets`` cut into its skin:
    (side, x from, x to, floor), the floor as a share of the thickness
    there from the other side, the walls straight across (a servo bay's);
    a floor over 1 stands out of the skin instead (a horn's mount)."""
    from flight.sections import _interp_surface, _monotonic, split

    upper, lower = split(foil)
    upper, lower = _monotonic(upper), _monotonic(lower)
    xs = [0.5 * (1.0 - math.cos(math.pi * i / (points - 1))) for i in range(points)]
    sides = {"upper": upper, "lower": lower}
    out = {}
    for side in ("upper", "lower"):
        skin, other = sides[side], sides["lower" if side == "upper" else "upper"]
        cuts = [(a, b, f) for s, a, b, f in pockets if s == side]
        here = sorted(set(xs + [x for a, b, _ in cuts for x in (a, b)]))
        pts = []
        for x in here:
            y, o = _interp_surface(skin, x), _interp_surface(other, x)
            floor = o + next((f for a, b, f in cuts if a <= x <= b), 1.0) * (y - o)
            if any(abs(x - a) < 1e-12 for a, _, _ in cuts):
                pts += [(x, y), (x, floor)]  # the wall in
            elif any(abs(x - b) < 1e-12 for _, b, _ in cuts):
                pts += [(x, floor), (x, y)]  # the wall out
            else:
                pts.append((x, floor))
        out[side] = pts
    return list(reversed(out["upper"])) + out["lower"][1:]
