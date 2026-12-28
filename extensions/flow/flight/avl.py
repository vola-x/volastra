"""AVL as a flight engine, driven by commands on its standard input.

AVL (Athena Vortex Lattice; Mark Drela and Harold Youngren, MIT; GPL;
tested with 3.40b, MIT's Apple Silicon build) is a vortex lattice made for
stability: trim, stability derivatives, the neutral point, control
derivatives about each control's hinge, and the eigenmodes from a mass
file. The app takes its stability derivatives as the reference (flow5's yaw terms are wrong) and runs it as a separate
program over files and its standard input, as it runs its engine, OpenFOAM
and flow5; nothing here links to it. What was learnt driving it:


- It reads its menus' commands line by line from stdin (``LOAD``,
  ``MASS``, ``OPER``, ``A PM 0``, ``X``, ``ST <file>``, ``MODE``, ...)
  and exits 0 on ``QUIT``; when the commands run out first it stops with
  status 2. ``ST``, ``FT``, ``FS`` and ``W`` write to a file named on the
  next line, and ask before overwriting one, so every case writes into a
  fresh folder.
- Its plotting library (X11, linked in) opens a window for any plot and
  aborts without a display: the graphics are switched off first
  (``PLOP``, ``G``) and it runs without DISPLAY.
- A wing's left half written as its own surface must run from its tip to
  the root (increasing y), or its camber turns upside down; and both
  halves must be one ``COMPONENT``, or they see each other through a
  finite core and lose 18% of their lift slope. Written so, the halves
  give exactly what ``YDUPLICATE`` gives, and any mix of controls works.
  AVL's upper side is x cross the way the sections run: a fin is a
  surface of its own, a pair's left one running back from its tip, and
  a winglet (``Wing.joins``) starts at its wing's tip in its wing's
  component.
- Controls: a ``CONTROL`` line per input (pitch, roll, yaw) on every
  section of a surface, its gain the mix's: AVL sums them, so its control
  variables are the pilot's inputs. Positive is a right-handed turn about
  the hinge vector; written pointing to +y on both halves, trailing edge
  down. The hinge is the user's: where it crosses each section, and its
  direction.
- The trailing legs' forces (its default) give a straight wing roll from
  sideslip, -CL (x_te - x_cp) / b; the built-in lattice now has them too.
- ``MODE`` linearises about the run case's "elevation" as the body's
  pitch: 0 unless set, which is a dive at the angle of attack. Level
  flight needs ``E`` set to the trimmed angle (``C1`` does not set it).
- Its eigenmodes include the air's apparent mass and inertia (printed
  when the mass file is read); the app's modes (``modes``) leave them
  out, so on a light wing AVL's short period and roll are some 10% slower.
- The mass file's Ixz is the integral of x z dm in its geometry axes,
  which are the app's aircraft axes (two point masses give the tensor
  that one item with that Ixz gives).
- Forces and moments come out in the usual axes (x forward, z down) and
  its stability derivatives per radian in stability axes (Cl', Cn'),
  sideslip positive from the right: the app's signs, no flips. Control
  derivatives are per degree.
- No profile drag unless each section is given a drag polar (``CDCL``);
  here none: its drag is induced only, and the analysis takes the
  profile drag from the polar's engine.

Responsibilities: ``AVL.locate`` (``CAD_AVL``, then PATH, then
``~/.local/bin/avl``); ``write_case`` (the files and the commands for
one case); ``parse_values``, ``parse_strips``, ``parse_modes`` (what it
writes); ``AVL.run`` (the cases, one AVL per run, cancellable, timed out).
"""

from __future__ import annotations

import math
import os
import re
import shutil
import subprocess
import threading
import time
from typing import Dict, List, Optional, Sequence, Tuple

from flow.foam import Cancelled, run_program

from .engine import (
    Case,
    Engine,
    EngineMissing,
    OnEvent,
    PolarCase,
    PolarResult,
    Result,
    StabilityCase,
    StabilityResult,
    drag_at,
)
from .model import G, INPUTS, Air, Aircraft, ControlSurface, Derivatives, PolarPoint, Reference, SpanLoad, Station, Trim
from .planform import ConfiguredWing, configure, reference, semispan
from .sections import hinge_at

MISSING_MESSAGE = (
    "The flight analysis takes its stability from AVL, which is not installed. "
    "Get it from web.mit.edu/drela/Public/web/avl (free, GPL) and put it on the path "
    "(or tell Flow where it is in Settings › Flow), then run the analysis again. "
    "Without it a built-in estimate gives the stability, more roughly."
)

_HOME_BINARY = os.path.expanduser("~/.local/bin/avl")

# Vortices along the chord, and strips on a half wing (shared among its
# intervals by their width). The referee runs used 12 x 24; AVL solves
# the showcase at either in a fraction of a second.
CHORD_PANELS = {"quick": 12, "careful": 20}
SPAN_PANELS = {"quick": 24, "careful": 48}

# One AVL run should take well under a second; the machine may be busy.
TIMEOUT = 120.0


def _executable(path: Optional[str]) -> bool:
    return bool(path) and os.path.isfile(path) and os.access(path, os.X_OK)


def _env() -> Dict[str, str]:
    """The environment AVL runs in: no DISPLAY, so it can never open a
    window, whatever a command asks."""
    env = dict(os.environ)
    env.pop("DISPLAY", None)
    return env


def _version_of(binary: str) -> str:
    try:
        out = subprocess.run(
            [binary], input=b"QUIT\n", stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=30, env=_env()
        ).stdout
    except (OSError, subprocess.SubprocessError):
        return ""
    m = re.search(rb"Version\s+([\d.]+\w*)", out)
    return m.group(1).decode() if m else ""


# ------------------------------------------------------------------ writing


def _f(v: float) -> str:
    """A number as AVL's Fortran reads it."""
    if abs(v) < 1e-12:
        return "0"
    return "%.9g" % v


class _Foils:
    """Each distinct airfoil written once as a ``.dat`` (its name on the
    first line, then Selig's order), for ``AFILE``: AVL takes the camber
    line from the coordinates."""

    def __init__(self, folder: str):
        self.folder = folder
        self.names: Dict[Tuple[Tuple[float, float], ...], str] = {}

    def file(self, points: Sequence[Tuple[float, float]]) -> str:
        key = tuple((round(x, 7), round(y, 7)) for x, y in points)
        if key not in self.names:
            name = "f%d.dat" % (len(self.names) + 1)
            self.names[key] = name
            with open(os.path.join(self.folder, name), "w", encoding="utf-8") as f:
                f.write(name[:-4] + "\n")
                for x, y in key:
                    f.write(" %.7f %.7f\n" % (x, y))
        return self.names[key]


def used_inputs(aircraft: Aircraft) -> List[str]:
    """The pilot's inputs some control surface answers to, in INPUTS
    order: AVL's control variables D1, D2, ... in this order."""
    return [k for k in INPUTS if any(abs(c.mix.get(k, 0.0)) > 0.0 for c in aircraft.controls)]


def _hinge_vector(c: ControlSurface) -> Tuple[float, float, float]:
    """The hinge's direction, pointing to +y: a right-handed turn about it
    is trailing edge down on either half."""
    (ax, ay, az), (bx, by, bz) = c.hinge
    v = (bx - ax, by - ay, bz - az)
    if v[1] < 0.0:
        v = (-v[0], -v[1], -v[2])
    n = math.sqrt(v[0] ** 2 + v[1] ** 2 + v[2] ** 2)
    return (v[0] / n, v[1] / n, v[2] / n)


def _surface(
    title: str,
    component: int,
    stations: Sequence[Station],
    on: Sequence[str],
    controls: Dict[str, ControlSurface],
    inputs: Sequence[str],
    foils: _Foils,
    chord_panels: int,
    span_panels: int,
    drag: Sequence[Tuple[float, float]] = (),
    semispan: float = 0.0,
) -> str:
    """One ``SURFACE``: its sections in the given order (AVL takes the
    upper side as x cross the way they run: a right half and a fin out
    from the root, a left half back to it), each with its strips to the
    next, its airfoil, its profile drag when known (a flat ``CDCL``: the
    drag at this point, which AVL then applies along each strip's own
    wind), and a ``CONTROL`` per input where a control surface is.
    ``span_panels`` strips over ``semispan`` (the main wing's half span;
    this surface's own length when 0), so a fin gets them as densely as
    the wing, two at least between any two sections."""
    les = [s.leading_edge for s in stations]
    widths = [math.hypot(b[1] - a[1], b[2] - a[2]) for a, b in zip(les, les[1:])]
    total = semispan or sum(widths) or 1.0
    out = ["SURFACE", title, "%d 1.0" % chord_panels, "COMPONENT", "%d" % component]
    for i, st in enumerate(stations):
        if i < len(widths):
            w = widths[i]
            n = 1 if w < 0.01 * total else max(2, int(round(span_panels * w / total)))
        else:
            n = 1
        x, y, z = st.leading_edge
        out.append("SECTION")
        out.append("%s %s %s %s %s %d 1.0" % (_f(x), _f(y), _f(z), _f(st.chord), _f(st.twist), n))
        out.append("AFILE")
        out.append(foils.file(st.airfoil.points))
        cd = drag_at(drag, y)
        if cd is not None and cd > 0.0:
            out.append("CDCL")
            out.append("-2.0 %s 0.0 %s 2.0 %s" % (_f(cd), _f(cd), _f(cd)))
        name = on[i] if i < len(on) else ""
        c = controls.get(name) if name else None
        if c is not None:
            xh = min(0.99, max(0.01, hinge_at(c.hinge, st)[0]))
            hx, hy, hz = _hinge_vector(c)
            for k in inputs:
                out.append("CONTROL")
                out.append(
                    "%s %s %s %s %s %s 1.0" % (k, _f(c.mix.get(k, 0.0)), _f(xh), _f(hx), _f(hy), _f(hz))
                )
    return "\n".join(out) + "\n"


def _ordered(stations: Sequence[Station], on: Sequence[str], left: bool) -> Tuple[List[Station], List[str]]:
    """Sections in the order AVL needs for the upper side to stay the
    upper side (it is x cross the way they run): a right half or a fin
    out from its root, as configured; a left half, the mirror of a right
    one, back from its tip to its root (a wing's along +y, a left
    winglet's down its height and in to the wing's root)."""
    if left:
        return list(reversed(stations)), list(reversed(on))
    return list(stations), list(on)


def avl_file(
    title: str,
    wings: Sequence[ConfiguredWing],
    aircraft: Aircraft,
    ref: Reference,
    foils: _Foils,
    detail: str = "quick",
    section_drag: Optional[Dict[str, List[Tuple[float, float]]]] = None,
) -> Tuple[str, List[str]]:
    """The ``.avl`` (metres) for configured wings (their controls neutral;
    AVL turns them), and each surface's wing name in the order written
    (AVL numbers its surfaces so). ``section_drag``: each wing's profile
    drag along its span (``StabilityCase.section_drag``)."""
    cg = aircraft.mass.cg if aircraft.mass else (0.0, 0.0, 0.0)
    head = [
        title.replace("\n", " ")[:60] or "aircraft",
        "0.0",  # Mach
        "0 0 0.0",  # no symmetry: sideslip and rates are asymmetric
        "%s %s %s" % (_f(ref.area), _f(ref.chord), _f(ref.span)),
        "%s %s %s" % (_f(cg[0]), _f(cg[1]), _f(cg[2])),  # moments about the CG
    ]
    controls = {c.name: c for c in aircraft.controls}
    inputs = used_inputs(aircraft)
    nc, ns = CHORD_PANELS.get(detail, 12), SPAN_PANELS.get(detail, 24)
    parts = []
    names = []
    section_drag = section_drag or {}
    half = semispan(aircraft)
    # one component per wing, a fin that grows from a wing's tip in that
    # wing's: they share the tip's edge, and across components AVL's
    # vortices have finite cores (it would weaken the junction)
    index = {w.name: k + 1 for k, w in enumerate(wings)}
    for w in wings:
        component = index.get(w.joins, index[w.name])
        # a winglet's profile drag: its own, else the wing's out past its
        # tip (flow5 gives the winglet as more strips of that wing)
        drag = section_drag.get(w.name) or section_drag.get(w.joins, [])
        right, on_right = _ordered(w.right, w.surfaces_right, False)
        parts.append(_surface(w.name, component, right, on_right, controls, inputs, foils, nc, ns, drag, half))
        names.append(w.name)
        if w.left is not None:
            left, on_left = _ordered(w.left, w.surfaces_left, True)
            parts.append(
                _surface(w.name + " left", component, left, on_left, controls, inputs, foils, nc, ns, drag, half)
            )
            names.append(w.name)
    return "\n".join(head) + "\n" + "".join(parts), names


def mass_file(aircraft: Aircraft, air: Air) -> str:
    """The ``.mass``: SI units, the air's density, one item at the CG
    with the inertia about it (Ixz = integral of x z dm, aircraft axes,
    which AVL's geometry axes are)."""
    m = aircraft.mass
    if m is None:
        raise ValueError("a mass file needs the aircraft's mass")
    ixx, iyy, izz, ixz = m.inertia
    x, y, z = m.cg
    return (
        "# %s\nLunit = 1.0 m\nMunit = 1.0 kg\nTunit = 1.0 s\n\ng   = %s\nrho = %s\n\n"
        "#  mass  x  y  z  Ixx  Iyy  Izz  Ixy  Ixz  Iyz\n"
        "%s %s %s %s %s %s %s 0 %s 0\n"
        % (aircraft.name, _f(G), _f(air.density), _f(m.mass), _f(x), _f(y), _f(z), _f(ixx), _f(iyy), _f(izz), _f(ixz))
    )


_START = ["PLOP", "G", ""]  # graphics off: no plot can open a window


def _controls(inputs: Sequence[str], values: Dict[str, float]) -> List[str]:
    return ["D%d D%d %s" % (i + 1, i + 1, _f(values.get(k, 0.0))) for i, k in enumerate(inputs)]


def polar_commands(case: PolarCase, inputs: Sequence[str]) -> str:
    """Each angle solved, its totals and strips written (``ft<i>``,
    ``fs<i>``)."""
    cmds = list(_START) + ["LOAD aircraft.avl", "OPER"] + _controls(inputs, case.inputs)
    cmds.append("B B %s" % _f(case.beta))
    for i, a in enumerate(case.alphas):
        cmds += ["A A %s" % _f(a), "X", "FT", "ft%d.txt" % i, "FS", "fs%d.txt" % i]
    cmds += ["", "QUIT"]
    return "\n".join(cmds) + "\n"


def trim_commands(case: StabilityCase, inputs: Sequence[str], cl: Optional[float] = None) -> str:
    """The first of a stability case's two runs: the angle where the
    moment about the CG is zero, with the inputs set; or, given the lift
    coefficient of level flight at the case's speed, the angle that gives
    it and the pitch input that trims there."""
    cmds = list(_START) + ["LOAD aircraft.avl", "OPER"] + _controls(inputs, case.inputs)
    if cl is not None and "pitch" in inputs:
        d = "D%d" % (list(inputs).index("pitch") + 1)
        cmds += ["A C %s" % _f(cl), "%s PM 0" % d]
    elif cl is not None and case.hold_lift:
        cmds.append("A C %s" % _f(cl))  # nothing to trim with: the lift held
    else:
        cmds.append("A PM 0")
    cmds += ["X", "FT", "trim.txt", "", "QUIT"]
    return "\n".join(cmds) + "\n"


def stability_commands(
    case: StabilityCase,
    inputs: Sequence[str],
    speed: float,
    alpha: float,
    modes: bool,
    settings: Optional[Dict[str, float]] = None,
    cl: Optional[float] = None,
) -> str:
    """The second run: trimmed again (at ``settings``, the inputs the
    first run found, else the case's), the speed and the body's pitch (the
    trimmed angle: level flight) set for the eigenmodes, the derivatives,
    totals and strips written, then the eigenmodes."""
    cmds = list(_START) + ["LOAD aircraft.avl", "MASS aircraft.mass", "MSET 0", "OPER"]
    cmds += _controls(inputs, case.inputs if settings is None else settings)
    # trimmed by the angle; with nothing to trim with, the lift held (``cl``)
    hold = "A C %s" % _f(cl) if cl is not None and case.hold_lift else "A PM 0"
    cmds += [hold, "M", "V %s" % _f(speed), "E %s" % _f(alpha), ""]
    cmds += ["X", "ST", "st.txt", "FT", "ft.txt", "FS", "fs.txt", ""]
    if modes:
        cmds += ["MODE", "N", "W", "eigen.txt", ""]
    cmds.append("QUIT")
    return "\n".join(cmds) + "\n"


def write_case(
    case: Case, aircraft: Aircraft, air: Air, folder: str, ref: Optional[Reference] = None
) -> Tuple[List[str], List[str]]:
    """Write the geometry, the mass and the foils for one case into
    ``folder`` (made afresh); return the inputs in AVL's control order,
    and the wing of each surface in AVL's order."""
    if os.path.isdir(folder):
        shutil.rmtree(folder)
    os.makedirs(folder)
    ref = ref or aircraft.reference or reference(aircraft)
    foils = _Foils(folder)
    wings = configure(aircraft, {})  # stations at the controls' ends; AVL turns them
    drag = case.section_drag if isinstance(case, StabilityCase) else None
    text, names = avl_file(aircraft.name, wings, aircraft, ref, foils, case.detail, drag)
    with open(os.path.join(folder, "aircraft.avl"), "w", encoding="utf-8") as f:
        f.write(text)
    if aircraft.mass is not None:
        with open(os.path.join(folder, "aircraft.mass"), "w", encoding="utf-8") as f:
            f.write(mass_file(aircraft, air))
    return used_inputs(aircraft), names


# ------------------------------------------------------------------ reading

_VALUE = re.compile(r"([A-Za-z][\w'/]*)\s*=\s*([-+]?(?:\d+\.?\d*|\.\d+)(?:[EeDd][-+]?\d+)?)")


def parse_values(text: str) -> Dict[str, float]:
    """Every ``name = number`` in an ``FT`` or ``ST`` file, the first of
    each name (``ST`` ends with "Clb Cnr / Clr Cnb = ...", which is not
    Cnb)."""
    out: Dict[str, float] = {}
    for name, value in _VALUE.findall(text):
        if name not in out:
            out[name] = float(value.replace("D", "E").replace("d", "e"))
    return out


def parse_strips(text: str) -> List[Tuple[int, List[Dict[str, float]]]]:
    """An ``FS`` file's strips, per surface (AVL's number from 1): each
    strip's columns by name (Yle, Chord, cl, cd, cdv, ...)."""
    out: List[Tuple[int, List[Dict[str, float]]]] = []
    surface = 0
    header: Optional[List[str]] = None
    rows: List[Dict[str, float]] = []
    for line in text.splitlines():
        m = re.match(r"\s*Surface\s*#\s*(\d+)", line)
        if m:
            if header is not None and rows:
                out.append((surface, rows))
            surface, header, rows = int(m.group(1)), None, []
            continue
        words = line.split()
        if words[:2] == ["j", "Xle"]:
            header = words
            continue
        if header is not None and len(words) == len(header):
            try:
                rows.append(dict(zip(header, (float(w) for w in words))))
            except ValueError:
                pass
    if header is not None and rows:
        out.append((surface, rows))
    return out


_MODE = re.compile(r"^\s*mode\s+\d+:\s*(\S+)\s+(\S+)")
_LON = ("u", "w", "q", "the")
_LAT = ("v", "p", "r", "phi")


def parse_modes(log: str) -> Tuple[List[complex], List[complex]]:
    """The eigenvalues ``MODE`` prints (``mode k: re im`` and the
    eigenvector under each), as (longitudinal, lateral) by which states
    the eigenvector moves."""
    lon: List[complex] = []
    lat: List[complex] = []
    lines = log.splitlines()
    for i, line in enumerate(lines):
        m = _MODE.match(line)
        if not m:
            continue
        try:
            root = complex(float(m.group(1)), float(m.group(2)))
        except ValueError:
            continue
        size = {"lon": 0.0, "lat": 0.0}
        for row in lines[i + 1 : i + 5]:
            for name, re_, im in re.findall(r"(\w+)\s*:\s*(\S+)\s+(\S+)", row):
                try:
                    v = math.hypot(float(re_), float(im))
                except ValueError:
                    continue
                if name in _LON:
                    size["lon"] += v
                elif name in _LAT:
                    size["lat"] += v
        (lon if size["lon"] >= size["lat"] else lat).append(root)
    return lon, lat


def parse_eigen_file(text: str) -> List[complex]:
    """The ``W`` file: "run  real  imaginary" per root."""
    out = []
    for line in text.splitlines():
        words = line.split()
        if len(words) == 3 and not line.lstrip().startswith("#"):
            try:
                out.append(complex(float(words[1]), float(words[2])))
            except ValueError:
                pass
    return out


def parse_apparent_mass(log: str) -> Optional[Tuple[float, float, float, float]]:
    """The air's apparent mass and inertia AVL adds in its eigenmodes,
    as it prints them after reading a mass file: (mzz, Ixx, Iyy, Izz)."""
    i = log.find("Apparent mass, inertia")
    if i < 0:
        return None
    nums = []
    for line in log[i:].splitlines()[1:12]:
        if "|" in line:
            inner = line.split("|")[1]
            nums.append([float(w) for w in inner.split()])
    if len(nums) < 6:
        return None
    return (nums[2][-1], nums[3][0], nums[4][0], nums[5][-1])


def _read(path: str) -> str:
    try:
        with open(path, "r", encoding="utf-8", errors="replace") as f:
            return f.read()
    except OSError:
        return ""


# What AVL prints when something is wrong with its input.
_FAILURES = re.compile(r"\*\*\*|error|not found|cannot|singular|NaN", re.I)


def _failure(log: str) -> str:
    for line in log.splitlines():
        if _FAILURES.search(line) and not line.startswith("$ ") and "floating-point exceptions" not in line:
            return line.strip()
    return ""


# ------------------------------------------------------------------- engine


_DERIVATIVES = {
    "CLa": "CL_a", "Cma": "Cm_a", "CLq": "CL_q", "Cmq": "Cm_q",
    "CYb": "CY_b", "Clb": "Cl_b", "Cnb": "Cn_b",
    "CYp": "CY_p", "Clp": "Cl_p", "Cnp": "Cn_p",
    "CYr": "CY_r", "Clr": "Cl_r", "Cnr": "Cn_r",
}  # fmt: skip
_CONTROL = {"CL": "CL", "CY": "CY", "Cl": "Cl", "Cm": "Cm", "Cn": "Cn"}


def derivatives_from(values: Dict[str, float], inputs: Sequence[str]) -> Derivatives:
    """AVL's stability-axis derivatives (``ST``) in the app's names; its
    signs are the app's. Control derivatives per radian of each input
    (AVL's are per degree)."""
    d = Derivatives({ours: values[theirs] for theirs, ours in _DERIVATIVES.items() if theirs in values})
    for i, k in enumerate(inputs):
        tag = "d%02d" % (i + 1)
        got = {
            ours: values[theirs + tag] * 180.0 / math.pi for theirs, ours in _CONTROL.items() if theirs + tag in values
        }
        if got:
            d.controls[k] = got
    return d


def _point(v: Dict[str, float], speed: float) -> PolarPoint:
    return PolarPoint(
        alpha=v.get("Alpha", 0.0),
        beta=v.get("Beta", 0.0),
        speed=speed,
        CL=v.get("CLtot", 0.0),
        CD=v.get("CDtot", 0.0),
        CD_induced=v.get("CDind", 0.0),
        CD_profile=v.get("CDvis", 0.0),
        CY=v.get("CYtot", 0.0),
        Cl=v.get("Cl'tot", 0.0),
        Cm=v.get("Cmtot", 0.0),
        Cn=v.get("Cn'tot", 0.0),
    )


def span_loads(text: str, names: Sequence[str], air: Air, speed: float) -> List[SpanLoad]:
    """An ``FS`` file's strips as span loads, one per wing (its halves
    joined, sorted along y)."""
    by: Dict[str, List[Dict[str, float]]] = {}
    for surface, rows in parse_strips(text):
        name = names[surface - 1] if 0 < surface <= len(names) else "surface %d" % surface
        by.setdefault(name, []).extend(rows)
    out = []
    for name, rows in by.items():
        rows = sorted(rows, key=lambda r: (r.get("Yle", 0.0), r.get("Zle", 0.0)))
        out.append(
            SpanLoad(
                z=[r.get("Zle", 0.0) for r in rows],
                y=[r.get("Yle", 0.0) for r in rows],
                reynolds=[air.reynolds(speed, r.get("Chord", 0.0)) for r in rows],
                cl=[r.get("cl", 0.0) for r in rows],
                cd_induced=[r.get("cd", 0.0) - r.get("cdv", 0.0) for r in rows],
                cd_profile=[r.get("cdv", 0.0) for r in rows],
                chord=[r.get("Chord", 0.0) for r in rows],
                wing=name,
            )
        )
    return out


def _level_speed(aircraft: Aircraft, ref: Reference, air: Air, cl: float) -> Optional[float]:
    if aircraft.mass is None or cl <= 0.0:
        return None
    return math.sqrt(2.0 * aircraft.mass.weight / (air.density * ref.area * cl))


class AVL(Engine):
    """AVL found on this computer."""

    name = "AVL"
    profile_drag = False

    def __init__(self, binary: str, version: str = "", processes: int = 2, timeout: float = TIMEOUT):
        self.binary = binary
        self.version = version or _version_of(binary)
        self.processes = max(1, processes)
        self.timeout = timeout

    def __repr__(self) -> str:
        return "AVL(%r, %r)" % (self.binary, self.version)

    @staticmethod
    def locate() -> "Optional[AVL]":
        """``CAD_AVL`` (a wrong one is not replaced by another), else
        ``avl`` on PATH, else ``~/.local/bin/avl``. None when there is none."""
        override = os.environ.get("CAD_AVL")
        if override:
            return AVL(override) if _executable(override) else None
        on_path = shutil.which("avl")
        if on_path:
            return AVL(on_path)
        if _executable(_HOME_BINARY):
            return AVL(_HOME_BINARY)
        return None

    @staticmethod
    def require() -> "AVL":
        found = AVL.locate()
        if found is None:
            raise EngineMissing(MISSING_MESSAGE)
        return found

    def limitations(self, aircraft: Aircraft) -> List[str]:
        return [("AVL does not calculate profile drag. Its drag and glide only include "
                 "the induced drag.")] + (
            self.stability_limitations(aircraft)
        )

    def stability_limitations(self, aircraft: Aircraft) -> List[str]:
        if not aircraft.bodies:
            return []
        return [
            ("The stability is calculated from the wings only and leaves out %s. The "
             "side force and yaw stability of the bodies are not included.") % _names([b.name for b in aircraft.bodies])
        ]

    # ---- one run of AVL
    def _avl(self, folder: str, commands: str, tag: str, cancel: threading.Event) -> Tuple[int, str]:
        """Run AVL in ``folder`` on ``commands``; (exit status, its log).
        A run that outlasts ``timeout`` is stopped: (-1, log)."""
        path = os.path.join(folder, tag + ".in")
        with open(path, "w", encoding="utf-8") as f:
            f.write(commands)
        log = os.path.join(folder, tag + ".log")
        # stdin from the command file: run_program gives none, so a shell
        # that becomes AVL (exec) reads it; a cancel kills the session
        argv = ["/bin/sh", "-c", 'exec "$0" < "$1"', self.binary, path]
        stop = threading.Event()
        done = threading.Event()
        timed_out = [False]

        def watch():
            deadline = time.monotonic() + self.timeout
            while not done.wait(0.05):
                if cancel.is_set():
                    stop.set()
                    return
                if time.monotonic() > deadline:
                    timed_out[0] = True
                    stop.set()
                    return

        watcher = threading.Thread(target=watch, name="avl-watch", daemon=True)
        watcher.start()
        try:
            status = run_program(argv, folder, _env(), log, stop)
        except Cancelled:
            if timed_out[0] and not cancel.is_set():
                return -1, _read(log)
            raise
        finally:
            done.set()
            watcher.join()
        return status, _read(log)

    def run_one(self, case: Case, aircraft: Aircraft, air: Air, folder: str, cancel: threading.Event) -> Result:
        ref = aircraft.reference or reference(aircraft)
        inputs, names = write_case(case, aircraft, air, folder, ref)
        t0 = time.monotonic()
        try:
            if isinstance(case, StabilityCase):
                return self._stability(case, aircraft, air, ref, inputs, names, folder, cancel)
            return self._polar(case, aircraft, air, ref, inputs, names, folder, cancel)
        finally:
            with open(os.path.join(folder, "seconds"), "w") as f:
                f.write("%.3f\n" % (time.monotonic() - t0))

    def _trouble(self, status: int, log: str, what: str) -> str:
        if status == -1:
            return "AVL did not calculate %s within %.0f s" % (what, self.timeout)
        return _failure(log) or ("AVL stopped early (status %d) %s" % (status, what) if status else "")

    def _polar(self, case, aircraft, air, ref, inputs, names, folder, cancel) -> PolarResult:
        out = PolarResult(case.key)
        status, log = self._avl(folder, polar_commands(case, inputs), "polar", cancel)
        for i, a in enumerate(case.alphas):
            text = _read(os.path.join(folder, "ft%d.txt" % i))
            v = parse_values(text) if text else {}
            if "CLtot" not in v:
                out.skipped.append(a)
                continue
            speed = case.speed if case.speed else _level_speed(aircraft, ref, air, v["CLtot"])
            if speed is None:
                out.skipped.append(a)  # level flight at negative lift
                continue
            out.points.append(_point(v, speed))
            strips = _read(os.path.join(folder, "fs%d.txt" % i))
            if strips:
                out.span_loads[round(a, 6)] = span_loads(strips, names, air, speed)
        if not out.points:
            out.error = self._trouble(status, log, "the polar") or "no angle of attack could be solved"
        return out

    def _stability(self, case, aircraft, air, ref, inputs, names, folder, cancel) -> StabilityResult:
        out = StabilityResult(case.key)
        if aircraft.mass is None:
            out.error = "no mass"
            return out
        target = None
        if case.speed and ("pitch" in inputs or case.hold_lift):
            target = 2.0 * aircraft.mass.weight / (air.density * ref.area * case.speed ** 2)
        status, log = self._avl(folder, trim_commands(case, inputs, target), "trim", cancel)
        v = parse_values(_read(os.path.join(folder, "trim.txt")))
        if "CLtot" not in v or "Alpha" not in v:
            out.error = self._trouble(status, log, "the trim") or "the aircraft could not be trimmed"
            return out
        alpha, cl = v["Alpha"], v["CLtot"]
        speed = _level_speed(aircraft, ref, air, cl)
        if speed is None:
            out.error = "it trims only at negative lift"
            return out
        settings = dict(case.inputs)
        if target is not None and "pitch" in inputs:
            settings["pitch"] = v.get("pitch", settings.get("pitch", 0.0))
        modes = aircraft.mass.has_inertia
        cmds = stability_commands(case, inputs, speed, alpha, modes, settings, cl)
        status, log = self._avl(folder, cmds, "stability", cancel)
        st = _read(os.path.join(folder, "st.txt"))
        values = parse_values(st)
        if "CLa" not in values:
            out.error = self._trouble(status, log, "the stability derivatives") or "no stability derivatives"
            return out
        pitch = settings.get("pitch", 0.0) if target is not None and "pitch" in inputs else 0.0
        out.trim = Trim(values.get("Alpha", alpha), speed, values.get("CLtot", cl), values.get("CDtot", 0.0), pitch)
        out.derivatives = derivatives_from(values, inputs)
        if "Xnp" in values:
            out.neutral_point = values["Xnp"]
        out.span_loads = span_loads(_read(os.path.join(folder, "fs.txt")), names, air, speed)
        if modes:
            lon, lat = parse_modes(log)
            out.eigenvalues = lon + lat
        return out

    def run(
        self,
        aircraft: Aircraft,
        air: Air,
        cases: Sequence[Case],
        workdir: str,
        on_event: Optional[OnEvent] = None,
        cancel: Optional[threading.Event] = None,
    ) -> Dict[str, Result]:
        aircraft.check()
        cancel = cancel or threading.Event()
        results: Dict[str, Result] = {}
        lock = threading.Lock()
        todo = list(cases)
        done = [0]
        errors: List[BaseException] = []

        def worker():
            while True:
                with lock:
                    if not todo or cancel.is_set() or errors:
                        return
                    case = todo.pop(0)
                try:
                    r = self.run_one(case, aircraft, air, os.path.join(workdir, "avl-" + _safe(case.key)), cancel)
                except BaseException as e:  # Cancelled, or a bug: stop the others
                    with lock:
                        errors.append(e)
                    return
                with lock:
                    results[case.key] = r
                    done[0] += 1
                    if on_event:
                        on_event("Analysing", done[0] / max(1, len(cases)))

        count = min(self.processes, len(todo)) or 1
        threads = [threading.Thread(target=worker, name="avl-%d" % i, daemon=True) for i in range(count)]
        for t in threads:
            t.start()
        for t in threads:
            t.join()
        if errors:
            raise errors[0]
        if cancel.is_set():
            raise Cancelled()
        return results


def _names(names: Sequence[str]) -> str:
    names = list(names)
    if len(names) == 1:
        return "the " + names[0]
    return ", ".join(names[:-1]) + " and " + names[-1]


def _safe(key: str) -> str:
    return re.sub(r"[^A-Za-z0-9_.-]", "_", key) or "case"
