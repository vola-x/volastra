"""Wing Geometry, a Flight Analysis report's plot: the wing
as the engines flew it, its sections as curves on the part, and where
Flow changed the shape for them.

The wing is shown as flow5 sees it, so that a
report's reader sees what its numbers come from. A run keeps it in its
summary (``flown``; small: each station's leading edge, chord, twist and
dihedral, its airfoil at ``POINTS`` points a surface) and the plot draws
it (``drawn``): every station of every wing as the engines get it (the
control surfaces' ends and the fins' feet added: ``planform.configure``),
both halves, the edges joining them, and in the warning tone what was
changed: an opening in the skin read across or a detail standing out of
it read under (``sections.bridge_recesses``, ``bridge_bumps``; every
engine) and, for flow5, a pointed tip ended short and the plate
fins its viscous polar leaves out (``flight.flow5``). flow5's sections
are its own (``xfoil_copy``: a corner of a nose rounded), so what is
drawn is what it was given.

Standard library only; Python 3.9+.
"""

from __future__ import annotations

from typing import Any, Dict, List, Optional, Sequence, Tuple

# points a surface of each section kept (the leading edge shared)
POINTS = 21
# the view's words for what Flow read across (``aircraft.Planform.openings``)
LABELS = {"opening": "Opening bridged", "bump": "Bump ignored"}


def _station_row(st: Any) -> list:
    """A station as the summary keeps it: leading edge (m), chord, twist,
    dihedral, the airfoil flat (x y x y ...) at ``POINTS`` a surface."""
    from flight.sections import resample

    foil = resample(st.airfoil, POINTS)
    flat = [round(v, 4) for p in foil.points for v in p]
    return [round(v, 5) for v in st.leading_edge] + [round(st.chord, 5), round(st.twist, 3),
                                                     round(st.dihedral, 3), flat]


def _station(row: Sequence[Any]) -> Any:
    from flight.model import Airfoil, Station

    flat = row[6]
    pts = [(flat[i], flat[i + 1]) for i in range(0, len(flat) - 1, 2)]
    return Station((row[0], row[1], row[2]), row[3], row[4], Airfoil("", pts), row[5])


def _trailing_edge(st: Any) -> Tuple[float, float, float]:
    """The middle of a section's trailing edge (a blunt one's two corners)."""
    pts = st.airfoil.points
    return st.point(1.0, 0.5 * (pts[0][1] + pts[-1][1]))


def _bridge(st: Any, side: str, x0: float, x1: float) -> List[List[float]]:
    """The run of ``st``'s surface a recess was read across (aircraft
    axes, m)."""
    from flight.sections import _interp_surface, _monotonic, split

    upper, lower = split(st.airfoil)
    surface = _monotonic(upper if side == "upper" else lower)
    xs = [x0] + [p[0] for p in surface if x0 < p[0] < x1] + [x1]
    return [[round(v, 5) for v in st.point(x, _interp_surface(surface, x))] for x in xs]


def flown(aircraft: Any, openings: Sequence[Tuple[Any, str, float, float, str]], engine: str, air: Any) -> dict:
    """What a report keeps of the wing as ``engine`` (the polars') flew
    it: ``{"engine", "wings": [{name, kind, mirror, left_out, stations}],
    "changed": [{what, label, lines, mirror, at}], "noses"}`` (``noses``:
    flow5 had a nose that is a corner rounded). ``openings``:
    ``aircraft.Planform.openings`` (each the station read, the side, where
    the bridge runs in chords, "opening" or "bump")."""
    from flight.planform import configure, reference

    plates: List[str] = []
    noses = False
    if engine == "flow5":
        from flight.flow5 import TIP_RE, clip_tips, plate_fins, slowest, xfoil_copy

        copy = xfoil_copy(aircraft)[0]
        noses = any(a.airfoil is not b.airfoil for v, w in zip(aircraft.wings, copy.wings)
                    for a, b in zip(v.stations, w.stations))
        plates = plate_fins(copy)
        whole = configure(copy, {})
        ref = aircraft.reference or reference(aircraft)
        flew = clip_tips(whole, TIP_RE * air.viscosity / slowest(aircraft, ref, air))[0]
    else:
        whole = flew = configure(aircraft, {})
    wings = []
    changed: List[dict] = []
    for full, w in zip(whole, flew):
        wings.append({"name": w.name, "kind": w.kind, "mirror": w.left is not None, "left_out": w.name in plates,
                      "stations": [_station_row(s) for s in w.right]})
        if w.right[-1] is not full.right[-1]:
            # the tip past where flow5 ends it: its outline from the cut
            cut, tip = w.right[-1], full.right[-1]
            line = [cut.leading_edge, tip.leading_edge, _trailing_edge(tip), _trailing_edge(cut), cut.leading_edge]
            changed.append({"what": "tip", "label": "flow5 analyses the tip up to here",
                            "lines": [[[round(v, 5) for v in p] for p in line]], "mirror": w.left is not None,
                            "at": [round(v, 5) for v in cut.leading_edge]})
    for name in plates:
        w = next(x for x in flew if x.name == name)
        changed.append({"what": "plate", "label": "Left out of flow5's drag",
                        "lines": [], "mirror": w.left is not None,
                        "at": [round(v, 5) for v in w.right[len(w.right) // 2].leading_edge]})
    marked = set()
    for st, side, x0, x1, kind in openings:
        mark = kind not in marked and st.leading_edge[1] >= 0.0
        line = _bridge(st, side, x0, x1)
        changed.append({"what": kind, "label": LABELS[kind] if mark else "", "lines": [line], "mirror": False,
                        "at": line[0] if mark else None})
        if mark:
            marked.add(kind)
    return {"engine": engine, "wings": wings, "changed": changed, "noses": noses}


def _mirror(line: Sequence[Sequence[float]]) -> List[List[float]]:
    return [[p[0], -p[1], p[2]] for p in line]


def drawn(geometry: dict, direction: str, root_offset: float) -> Optional[Dict[str, Any]]:
    """The plot's lines in the part's frame (mm): ``sections`` (every
    station flown, both halves), ``edges`` (each half's leading and
    trailing edges), ``changed`` (in the warning tone: the plate fins'
    sections, an opening's bridge, the tip flow5 leaves out) and
    ``marks`` (``{"at", "label"}``, on the right half); ``stations`` the
    main wing's stations a half. None for a report without it (run
    before that changed)."""
    from flight.planform import aircraft_to_part
    from flight.sections import section_points

    wings = (geometry or {}).get("wings") or []
    if not wings:
        return None

    def part(line: Sequence[Sequence[float]]) -> List[List[float]]:
        return [[round(v, 3) for v in aircraft_to_part((p[0], p[1] + root_offset, p[2]), direction)] for p in line]

    sections: List[list] = []
    edges: List[list] = []
    changed: List[list] = []
    for w in wings:
        stations = [_station(row) for row in w.get("stations") or []]
        outs = [[list(p) for p in section_points(st)] for st in stations]
        outs = [o + [o[0]] for o in outs if o]
        lines = [[list(st.leading_edge) for st in stations], [list(_trailing_edge(st)) for st in stations]]
        halves = [lambda l: l] + ([_mirror] if w.get("mirror") else [])
        for half in halves:
            for o in outs:
                (changed if w.get("left_out") else sections).append(part(half(o)))
            for l in lines:
                if len(l) > 1:
                    edges.append(part(half(l)))
    marks = []
    for c in geometry.get("changed") or []:
        for l in c.get("lines") or []:
            changed.append(part(l))
            if c.get("mirror"):
                changed.append(part(_mirror(l)))
        if c.get("label") and c.get("at"):
            marks.append({"at": part([c["at"]])[0], "label": c["label"]})
    main = next((w for w in wings if w.get("kind") == "main"), wings[0])
    return {"sections": sections, "edges": edges, "changed": changed, "marks": marks,
            "stations": len(main.get("stations") or [])}


def notes(geometry: dict) -> List[str]:
    """What was changed for the engines, in words, for the plot's tool
    pane and the report's section."""
    out: List[str] = []
    whats = {c.get("what") for c in (geometry or {}).get("changed") or []}
    if "opening" in whats:
        out.append("Openings in the skin are treated as closed")
    if "bump" in whats:
        out.append("Details that stand out of the skin, such as a control horn, are left out")
    if (geometry or {}).get("noses"):
        out.append("Sharp noses are rounded for flow5, because XFoil cannot solve them")
    if "tip" in whats:
        out.append(("Pointed tips are cut short for flow5, because XFoil cannot solve "
                    "very small chords. The rest has the drag of a flat plate."))
    if "plate" in whats:
        out.append(("Plate fins are left out of the drag from flow5. They have the drag "
                    "of a flat plate."))
    return out


__all__ = ["POINTS", "flown", "drawn", "notes"]
