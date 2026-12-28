"""flow5 as a flight engine, driven by its scripts (``flow5 -s``).

flow5 (GPL-3, techwinder/flow5; tested with 7.54) analyses planes made of
wing sections with a vortex lattice or panels, drag from XFoil run on
each section at its own Reynolds number, and stability with a mass and
inertia. The app runs it as a separate program over files, as it runs
its engine and OpenFOAM; nothing here links to it. What was learnt
driving it:

- ``flow5 -s script.xml -p`` reads an ``xflscript``: foil ``.dat``
  files, ``xflplane`` and ``xflPlanePolar`` files, angle ranges; it runs
  them, writes each polar and each operating point as text into
  ``<output_dir>/<project>/<plane>/``, prints its log on stdout and
  quits with status 0 whatever happened (failures are in the log). It
  makes its main window before running the script, so on macOS it is
  started hidden through LaunchServices (``Flow5.command``), from a
  background-only bundle of the app's so that it never shows in the
  Dock (``launcher``). It leaves its own settings alone.
- It writes every operating point into every polar's folder under one
  name per angle and speed, so two polars at the same angles overwrite
  each other's: one polar per run here (each run ~0.5 s plus the work).
- A foil read from a ``.dat`` has no flap (flaps are set in flow5's own
  editor), so control surfaces come as deflected airfoils
  (``planform.configure``), one plane per set of inputs.
- Its "csv" has no commas: columns are separated by spaces, headers by
  two or more (a header may hold one space: "Extra drag (N)").
- The reference area, span and chord must be given (CUSTOM): under
  PLANFORM a script's polar has them all zero and fails.
- The root element of a polar file is ``xflPlanePolar``, case and all.
- A winglet is written as more sections of its wing (flow5 builds a
  wing outwards with a dihedral per panel, mitres each section's foil
  between its panels, and mirrors it); a fin on its own as a FIN, one
  per side (a mirrored FIN mirrors about its own root), which flow5
  stands up with its upper side to +y. Its strips' "y(m)" is the span
  position along the wing: ``place_loads`` puts them back
  (checked on its panels exported as STL).
- A polar's rolling and yawing moments are about flow5's own axes (x
  back, z up), the opposite of the usual (a right roll is negative); its
  stability derivatives are in the usual stability axes, except that
  the columns named ``CLa`` and ``CLq`` are along its Z (down): minus
  the lift's. The eigenvalues are only in the log.

- It runs XFoil on every strip and drops a whole angle when one strip
  does not settle: it gets a working copy whose
  sections XFoil can settle (``xfoil_copy``), plate fins out of its
  viscous polar (``plate_fins``), no strip too small for XFoil
  (``strip_count``), pointed tips ended where XFoil can still run
  (``clip_tips``), what it was not given a flat plate's drag; the angles
  it still drops are filled in where that can be done well
  (``Flow5._fill``) and the rest said in words (``why_skipped``). A run
  has a time limit (``TIMEOUT``).

Responsibilities: ``Flow5.locate`` (``CAD_FLOW5``, then the usual
places); ``write_case`` (the files for one case); ``parse_polar``,
``parse_operating_point``, ``parse_eigenvalues`` (what it writes);
``Flow5.run`` (the cases, one flow5 per case, cancellable, each with a
time limit); ``launcher`` (the background-only bundle flow5 is launched
through on macOS).
"""

from __future__ import annotations

import glob
import hashlib
import json
import math
import os
import plistlib
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
from typing import Dict, List, NamedTuple, Optional, Sequence, Tuple
from xml.sax.saxutils import escape

import wire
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
)
from .model import Air, Aircraft, Derivatives, PolarPoint, Reference, SpanLoad, Station, Trim
from .planform import ConfiguredWing, configure, reference

MISSING_MESSAGE = (
    "Quick flight analysis needs flow5, which is not installed. "
    "Download it from flow5.tech (free, GPL) and put it in Applications "
    "(or tell Flow where it is in Settings › Flow), then run the analysis again."
)

_APPS = (
    "/Applications/flow5.app/Contents/MacOS/flow5",
    os.path.expanduser("~/Applications/flow5.app/Contents/MacOS/flow5"),
)

# flow5's names for the app's wing kinds; one MAINWING only.
_WING_TYPES = {"main": "MAINWING", "tail": "ELEVATOR", "fin": "FIN"}

# Panels: chordwise on every section, and spanwise on a half wing (shared
# among its strips by their width). flow5's own default is 13 x 19 on a
# half. Chordwise it is far too coarse for a reflexed section: on the
# showcase's, the lift and moment at zero angle (what a flying wing
# trims on) come out at half their converged values with 12 panels
# (CL0 0.0116, Cm0 0.0060), 0.0077 / 0.0097 with 24, 0.0061 / 0.0111 with
# 40, against 0.005 / 0.0128 converged (and thin-airfoil theory on a
# long wing). 40 costs a second more. Spanwise, a little finer than
# flow5's for the control surfaces' ends.
CHORD_PANELS = 40
SPAN_PANELS = 30

# XFoil and the strips it is given. flow5 runs XFoil
# on every strip and drops a whole angle when one does not settle: a
# sheet wing's knife-edged nose, a plate fin and the tiny chords of a
# raked tip each lost every angle. flow5 gets a working copy
# (``xfoil_copy``): noses with a corner filleted (``sections``), plate
# fins out of its viscous polar (``plate_fins``), and no strip whose chord
# gives a Reynolds number under RE_MIN at the slowest it flies (the weight
# carried at a lift coefficient of CL_SLOW): a panel gets fewer strips
# there, so the small chords share their neighbour's polar
# (``strip_count``). XFoil settled on Reynolds numbers of 3e4; at 1e4 it
# did not. The showcase's smallest, its winglets' tops, are 2.8e4 there.
RE_MIN = 2.0e4
CL_SLOW = 1.0
SLOW_FALLBACK = 10.0  # m/s, without a weight
# A flow5 run longer than this (seconds, by Detail) is stopped and its
# case fails in words: XFoil can retry a strip for good. The showcase's take a few seconds; a whole Quick
# analysis may take four minutes (the app's watchdog).
TIMEOUT = {"quick": 150.0, "careful": 600.0}

# Out of the Dock. LaunchServices gives an app its
# type (Foreground: a Dock icon) from the Info.plist of the bundle it
# launches, so flow5 is launched through a bundle of the app's whose
# Info.plist is flow5's with LSBackgroundOnly set and whose executable is
# a symbolic link to flow5's (``launcher``). flow5's own binary must run:
# a copy of it is killed on start, its signature binding it to its own
# Info.plist; a hard link would put an attribute on the app's file. In
# flow5, Qt makes the process a foreground app unless its main bundle (the
# real one, the binary's) says otherwise, or unless NO_TRANSFORM is set.
#: Where launchers are kept: None for the app's cache folder (``app_cache``).
CACHE_DIR: Optional[str] = None
NO_TRANSFORM = "QT_MAC_DISABLE_FOREGROUND_APPLICATION_TRANSFORM"
# flow5 can lose the end of its log: the analysis's last messages, which
# its threads hand to the main one, are dropped when it quits first
# ("Done operating point" in most runs, however it is launched; now and
# then the whole block from "Calculating eigenthings" on, the eigenvalues
# with it: 4 of 79 runs of the showcase's stability case through
# ``launcher``, none of 45 through flow5.app, under load; the derivatives
# are in files). Such a stability run is run again, this many times at
# most.
LOST_LOG_RETRIES = 2


def strip_count(n: int, c0: float, c1: float, min_chord: float) -> int:
    """How many of ``n`` cosine-spaced strips a panel from chord ``c0`` to
    ``c1`` keeps: fewer while its shortest strip (by the chord at its
    middle) is under ``min_chord``, at least one."""
    if min_chord <= 0.0:
        return n
    while n > 1:
        mids = [0.5 * (0.5 * (1 - math.cos(math.pi * k / n)) + 0.5 * (1 - math.cos(math.pi * (k + 1) / n)))
                for k in range(n)]
        if min(c0 + t * (c1 - c0) for t in mids) >= min_chord:
            break
        n -= 1
    return n


def slowest(aircraft: Aircraft, ref: Reference, air: Air) -> float:
    """The slowest it flies, for the strips' Reynolds numbers (m/s): its
    weight carried at a lift coefficient of ``CL_SLOW``."""
    if aircraft.mass is None or ref.area <= 0.0:
        return SLOW_FALLBACK
    return math.sqrt(2.0 * aircraft.mass.weight / (air.density * ref.area * CL_SLOW))


def min_chord(aircraft: Aircraft, ref: Reference, air: Air) -> float:
    """The shortest chord a strip of flow5's may have (m): ``RE_MIN`` at
    the slowest it flies."""
    return RE_MIN * air.viscosity / slowest(aircraft, ref, air)


def plate_fins(aircraft: Aircraft) -> List[str]:
    """The fins that are flat plates (most of their stations
    ``sections.is_plate``; a plate's top, rounded off, may not look it):
    XFoil cannot settle on their square edges, so flow5's viscous polar is
    run without them and their drag is a flat plate's (``fin_pieces``)."""
    from .sections import is_plate

    return [w.name for w in aircraft.wings
            if w.kind == "fin" and 2 * sum(1 for st in w.stations if is_plate(st.airfoil)) > len(w.stations)]


def fin_pieces(aircraft: Aircraft, names: Sequence[str]) -> List[Dict[str, float]]:
    """The named fins as ``flat_plate_drag``'s pieces: each one's area
    (both of a pair), mean chord and thickness."""
    from .sections import thickness

    out = []
    for w in aircraft.wings:
        if w.name not in names or len(w.stations) < 2:
            continue
        area = 0.0
        for a, b in zip(w.stations, w.stations[1:]):
            width = math.hypot(b.leading_edge[1] - a.leading_edge[1], b.leading_edge[2] - a.leading_edge[2])
            area += 0.5 * (a.chord + b.chord) * width
        height = span_length_of(w.stations)
        chord = area / height if height > 0 else w.stations[0].chord
        t = sum(thickness(st.airfoil) for st in w.stations) / len(w.stations)
        out.append({"area": area * (2.0 if w.symmetric else 1.0), "chord": chord, "thickness": t})
    return out


def span_length_of(stations: Sequence[Station]) -> float:
    return sum(math.hypot(b.leading_edge[1] - a.leading_edge[1], b.leading_edge[2] - a.leading_edge[2])
               for a, b in zip(stations, stations[1:]))


def xfoil_copy(aircraft: Aircraft) -> Tuple[Aircraft, List[str]]:
    """The aircraft as flow5 gets it, its sections ones XFoil can settle: a nose with a corner (``sections.nose_angle``)
    filleted; and what flow5 does differently, in plain words (the plate
    fins, ``plate_fins``, leave its viscous polar). The planform, and so
    every other engine's aircraft, is untouched."""
    from dataclasses import replace

    from .sections import CORNER_ANGLE, NOSE_RADIUS, fillet_nose, nose_angle

    plates = plate_fins(aircraft)
    noses = []
    wings = []
    for w in aircraft.wings:
        stations = []
        for st in w.stations:
            foil = st.airfoil
            if w.name not in plates and nose_angle(foil) < CORNER_ANGLE:
                foil = fillet_nose(foil)
                if w.name not in noses:
                    noses.append(w.name)
            stations.append(replace(st, airfoil=foil))
        wings.append(replace(w, stations=stations))
    notes = []
    if noses:
        notes.append(("XFoil cannot solve a sharp nose, so for the drag %s rounded to "
                      "%d%% of the chord. The mean line, which gives the lift, is not "
                      "changed.") % ("the %s's nose is" % noses[0] if len(noses) == 1 else
                                 "the noses of %s are" % _names(noses), round(100 * NOSE_RADIUS)))
    if plates:
        notes.append(("%s flat plates, and XFoil cannot solve their square edges. In the "
                      "polar, their drag is that of a flat plate and their lift is left "
                      "out. The neutral point, controls and stability include them.") % (
                         "The %s are" % plates[0] if len(plates) == 1 else "%s are" % _names(plates)))
    return replace(aircraft, wings=wings), notes


# A wing's tip that comes to a point (its last panel tapering to under
# POINTED of its inner chord, as a raked tip does) has chords near it no
# XFoil settles on: one strip over the last panel of a sheet wing's raked
# tip, at Reynolds number 3.6e4 and a local lift of 0.8, failed every
# angle from 7 degrees up. flow5's copy ends such a wing where its chord
# gives TIP_RE at the slowest it flies; the piece left out (half a
# percent of that wing's area) adds a flat plate's drag
# (``flat_plate_drag``) and its lift is left out of flow5's polar.
POINTED = 0.25
TIP_RE = 3.5e4


def clip_tips(wings: Sequence[ConfiguredWing], least: float) -> Tuple[List[ConfiguredWing], List[Dict[str, float]]]:
    """``wings`` with each pointed tip (``POINTED``) ended where the chord
    is ``least`` (m), and the pieces left out: ``{"area"}`` (both halves,
    m^2), ``{"chord"}`` (their mean) and ``{"thickness"}`` (in chords),
    for ``flat_plate_drag``. A wing a fin grows from is left whole."""
    from .sections import thickness

    out: List[ConfiguredWing] = []
    pieces: List[Dict[str, float]] = []
    tips = {w.joins for w in wings if w.joins}
    for w in wings:
        st = w.right
        if w.kind == "fin" or w.name in tips or len(st) < 2:
            out.append(w)
            continue
        a, b = st[-2], st[-1]
        if not (b.chord < POINTED * a.chord and b.chord < least <= a.chord):
            out.append(w)
            continue
        t = (a.chord - least) / (a.chord - b.chord)

        def cut(p: Station, q: Station) -> Station:
            le = tuple(u + t * (v - u) for u, v in zip(p.leading_edge, q.leading_edge))
            return Station(le, least, p.twist + t * (q.twist - p.twist), p.airfoil, p.dihedral)  # type: ignore[arg-type]

        width = math.hypot(b.leading_edge[1] - a.leading_edge[1], b.leading_edge[2] - a.leading_edge[2]) * (1 - t)
        halves = 2.0 if w.left is not None else 1.0
        pieces.append({"area": halves * 0.5 * (least + b.chord) * width, "chord": 0.5 * (least + b.chord),
                       "thickness": thickness(a.airfoil)})
        right = st[:-1] + [cut(a, b)]
        left = None
        if w.left is not None:
            left = w.left[:-1] + [cut(w.left[-2], w.left[-1])]
        out.append(ConfiguredWing(w.name, w.kind, w.symmetric, right, left, w.surfaces_right, w.surfaces_left,
                                  w.joins))
    return out, pieces


def flat_plate_drag(pieces: Sequence[Dict[str, float]], speed: float, ref: Reference, air: Air) -> float:
    """The pieces ``clip_tips`` left out as drag (a coefficient on the
    reference area): twice a flat plate's friction, laminar or turbulent
    (whichever is more), times the form factor the built-in lattice
    takes."""
    total = 0.0
    for p in pieces:
        re = max(air.reynolds(speed, p["chord"]), 1.0)
        cf = max(1.328 / math.sqrt(re), 0.074 / re ** 0.2 - 1700.0 / re)
        t = p.get("thickness", 0.0)
        total += 2.0 * cf * (1.0 + 2.0 * t + 60.0 * t ** 4) * p["area"]
    return total / ref.area if ref.area > 0 else 0.0


def clipped_tips(aircraft: Aircraft, ref: Reference, air: Air) -> Tuple[List[str], float]:
    """The wings ``clip_tips`` ends short for flow5, and the share of the
    reference area left out."""
    least = TIP_RE * air.viscosity / slowest(aircraft, ref, air)
    wings = configure(aircraft, {})
    _, pieces = clip_tips(wings, least)
    names = [w.name for w, c in zip(wings, clip_tips(wings, least)[0]) if c.right is not w.right]
    return names, sum(p["area"] for p in pieces) / ref.area if ref.area > 0 else 0.0


def small_strips(aircraft: Aircraft, ref: Reference, air: Air) -> List[str]:
    """The wings whose panels get fewer strips for XFoil (``strip_count``),
    by name: their smallest chords share a neighbour's polar."""
    least = min_chord(aircraft, ref, air)
    out = []
    for w in clip_tips(configure(aircraft, {}), TIP_RE * air.viscosity / slowest(aircraft, ref, air))[0]:
        st = w.right
        qc = [s.quarter_chord for s in st]
        widths = [math.hypot(b[1] - a[1], b[2] - a[2]) for a, b in zip(qc, qc[1:])]
        mains = [x for x in aircraft.wings if x.kind == "main"] or aircraft.wings[:1]
        total = sum(math.hypot(b.leading_edge[1] - a.leading_edge[1], b.leading_edge[2] - a.leading_edge[2])
                    for a, b in zip(mains[0].stations, mains[0].stations[1:])) or 1.0
        for i, width in enumerate(widths):
            if width < 0.01 * total:
                continue
            n = max(2, int(round(SPAN_PANELS * width / total)))
            if strip_count(n, st[i].chord, st[i + 1].chord, least) < n:
                out.append(w.name)
                break
    return out


def _executable(path: Optional[str]) -> bool:
    return bool(path) and os.path.isfile(path) and os.access(path, os.X_OK)


def _app_binary(path: str) -> str:
    """``/Applications/flow5.app`` to its binary; anything else as is."""
    if path.endswith(".app") and os.path.isdir(path):
        return os.path.join(path, "Contents", "MacOS", "flow5")
    return path


def _version_of(binary: str) -> str:
    plist = os.path.join(os.path.dirname(os.path.dirname(binary)), "Info.plist")
    try:
        with open(plist, "rb") as f:
            return str(plistlib.load(f).get("CFBundleShortVersionString", ""))
    except (OSError, ValueError, plistlib.InvalidFileException):
        pass
    try:
        out = subprocess.run([binary, "-v"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=30).stdout
        m = re.search(rb"v(\d+\.\d+)", out)
        return m.group(1).decode() if m else ""
    except (OSError, subprocess.SubprocessError):
        return ""


_launcher_lock = threading.Lock()


def _launcher_plist(app: str) -> Optional[Tuple[bytes, str]]:
    """The launcher's Info.plist and flow5's executable's name. The
    Info.plist is flow5's, background only, under an identifier of its
    own and opening no documents (so a double-clicked project still opens
    in flow5 itself). None without flow5's."""
    try:
        with open(os.path.join(app, "Contents", "Info.plist"), "rb") as f:
            info = plistlib.load(f)
    except (OSError, ValueError, plistlib.InvalidFileException):
        return None
    if not isinstance(info, dict):
        return None
    # flow5 7.54's has none: macOS then takes the bundle's name
    exe = info.get("CFBundleExecutable") or os.path.splitext(os.path.basename(app))[0]
    if not isinstance(exe, str) or os.sep in exe or not os.path.isfile(os.path.join(app, "Contents", "MacOS", exe)):
        return None
    # flow5's own, the host's id after it (``wire.APP``): whose launcher it is
    info["CFBundleIdentifier"] = str(info.get("CFBundleIdentifier") or "flow5") + "." + wire.APP.lower()
    info["LSBackgroundOnly"] = True
    for key in ("LSUIElement", "CFBundleDocumentTypes", "UTExportedTypeDeclarations",
                "UTImportedTypeDeclarations", "CFBundleURLTypes"):
        info.pop(key, None)
    return plistlib.dumps(info, sort_keys=True), exe


def _launcher_ok(bundle: str, plist: bytes, exe: str, binary: str) -> bool:
    try:
        with open(os.path.join(bundle, "Contents", "Info.plist"), "rb") as f:
            if f.read() != plist:
                return False
        return os.readlink(os.path.join(bundle, "Contents", "MacOS", exe)) == binary
    except OSError:
        return False


def app_cache() -> str:
    """``~/Library/Caches/<the app>``: named as the host names itself
    (``wire.APP``, cad-brand), so asked when a launcher is made."""
    return os.path.join(os.path.expanduser("~"), "Library", "Caches", wire.APP)


def launcher(app: str, cache: Optional[str] = None) -> Optional[str]:
    """A background-only bundle that starts the flow5 ``app``:
    ``<cache>/flow5/<key>/flow5.app`` (``CACHE_DIR``, else ``app_cache``), made
    once and kept, made anew when flow5's Info.plist changes. None when it
    cannot be made (no Info.plist, the cache not writable): flow5 is then
    started as it is.

    It holds its Info.plist (``_launcher_plist``), a symbolic link to
    flow5's executable and links to the rest of flow5's ``Contents``.
    Nothing in ``app`` is written, hard-linked or copied."""
    app = os.path.realpath(app)
    made = _launcher_plist(app)
    if made is None:
        return None
    plist, exe = made
    binary = os.path.join(app, "Contents", "MacOS", exe)
    key = hashlib.sha1(app.encode("utf-8")).hexdigest()[:12]
    folder = os.path.join(cache or CACHE_DIR or app_cache(), "flow5", key)
    bundle = os.path.join(folder, "flow5.app")
    with _launcher_lock:
        if _launcher_ok(bundle, plist, exe, binary):
            return bundle
        try:
            os.makedirs(folder, exist_ok=True)
            work = tempfile.mkdtemp(prefix=".making-", dir=folder)
        except OSError:
            return None
        try:
            new = os.path.join(work, "flow5.app")
            contents = os.path.join(new, "Contents")
            os.makedirs(os.path.join(contents, "MacOS"))
            with open(os.path.join(contents, "Info.plist"), "wb") as f:
                f.write(plist)
            os.symlink(binary, os.path.join(contents, "MacOS", exe))
            for name in sorted(os.listdir(os.path.join(app, "Contents"))):
                if name not in ("Info.plist", "MacOS", "_CodeSignature"):
                    os.symlink(os.path.join(app, "Contents", name), os.path.join(contents, name))
            if os.path.lexists(bundle):
                # an old one (flow5 updated); thrown away with ``work``
                try:
                    os.rename(bundle, os.path.join(work, "old.app"))
                except OSError:
                    pass
            try:
                os.rename(new, bundle)
            except OSError:
                pass  # another process made it at the same moment
        except OSError:
            return None
        finally:
            shutil.rmtree(work, ignore_errors=True)
        return bundle if _launcher_ok(bundle, plist, exe, binary) else None


# ------------------------------------------------------------------ writing


def _f(v: float) -> str:
    """A number as flow5 reads it (no exponent surprises, enough digits)."""
    if abs(v) < 1e-12:
        return "0"
    return "%.9g" % v


class _Foils:
    """Unique names for distinct airfoils, written once each as ``.dat``.
    flow5 matches a section's foil by the name on the file's first line,
    so names are plain and short ("f3")."""

    def __init__(self, folder: str):
        self.folder = folder
        self.names: Dict[Tuple[Tuple[float, float], ...], str] = {}
        self.files: List[str] = []

    def name(self, points: Sequence[Tuple[float, float]]) -> str:
        key = tuple((round(x, 7), round(y, 7)) for x, y in points)
        if key not in self.names:
            name = "f%d" % (len(self.names) + 1)
            self.names[key] = name
            path = os.path.join(self.folder, name + ".dat")
            with open(path, "w", encoding="utf-8") as f:
                f.write(name + "\n")
                for x, y in key:
                    f.write(" %.7f %.7f\n" % (x, y))
            self.files.append(path)
        return self.names[key]


def _sections_xml(
    w: ConfiguredWing,
    foils: _Foils,
    chord_panels: int,
    span_panels: int,
    semispan: float = 0.0,
    fin: bool = False,
    flip: bool = False,
    min_chord: float = 0.0,
) -> Tuple[str, Tuple[float, float, float]]:
    """A wing's <Sections>, and the wing's position (its root's quarter
    chord, less a quarter chord in x: flow5 places sections by their
    untwisted leading edge and twists them about the quarter chord).

    flow5 builds a wing outwards from its root: each section at a span
    position measured along the wing (not projected), each panel tilted
    by the dihedral given on its inboard section, each section's foil
    mitred between its two panels (their mean dihedral: checked on its
    panels, test_flight_flow5_real). So span positions and dihedrals come
    from the quarter-chord line in the y-z plane. ``span_panels`` strips
    over ``semispan`` (the main wing's half span; this wing's own when
    0). ``fin``: a FIN, built upright: flow5 turns it (Rx -90) from its
    own frame, where it runs along y with its upper side up, to one that
    runs up with its upper side to +y (its panels exported,
    test_flight_flow5_real): a dihedral there leans it towards +y, so
    its dihedrals are 90 degrees less the part's, signed across y.
    ``flip``: its foils upside down (a fin whose upper side is to -y:
    a right one's, or a fin's on the plane of symmetry, ``Station``).
    ``min_chord``: fewer strips on a panel whose narrowest would be
    shorter than this (``strip_count``)."""
    right = w.right
    left = w.left if w.left is not None else w.right
    qc = [s.quarter_chord for s in right]
    root = qc[0]
    # developed span along the quarter-chord line, and each strip's dihedral
    span = [0.0]
    dihedral = []
    for (x0, y0, z0), (x1, y1, z1) in zip(qc, qc[1:]):
        dy, dz = (y1 - y0) if fin else abs(y1 - y0), z1 - z0
        span.append(span[-1] + math.hypot(dy, dz))
        angle = math.degrees(math.atan2(dz, dy))
        dihedral.append(90.0 - angle if fin else angle)
    dihedral.append(dihedral[-1] if dihedral else 0.0)
    total = semispan or span[-1] or 1.0
    smallest = total * 0.01
    out = ["<Sections>"]
    for i, (s, l) in enumerate(zip(right, left)):
        width = span[i + 1] - span[i] if i + 1 < len(span) else 0.0
        if i + 1 == len(right):
            n, dist = 1, "UNIFORM"
        elif width < smallest:
            n, dist = 1, "UNIFORM"  # the gap at a control surface's end
        else:
            n = strip_count(max(2, int(round(span_panels * width / total))), s.chord, right[i + 1].chord, min_chord)
            dist = "COSINE" if n > 1 else "UNIFORM"
        x_offset = qc[i][0] - 0.25 * s.chord - root[0] + 0.25 * right[0].chord
        out.append(
            "<Section>"
            "<y_position>%s</y_position><Chord>%s</Chord><xOffset>%s</xOffset>"
            "<Dihedral>%s</Dihedral><Twist>%s</Twist>"
            "<x_number_of_panels>%d</x_number_of_panels><x_panel_distribution>COSINE</x_panel_distribution>"
            "<y_number_of_panels>%d</y_number_of_panels><y_panel_distribution>%s</y_panel_distribution>"
            "<Left_Side_FoilName>%s</Left_Side_FoilName><Right_Side_FoilName>%s</Right_Side_FoilName>"
            "</Section>"
            % (
                _f(span[i]),
                _f(s.chord),
                _f(x_offset),
                _f(dihedral[i]),
                _f(s.twist),
                chord_panels,
                n,
                dist,
                escape(foils.name(_flipped(l.airfoil.points) if flip else l.airfoil.points)),
                escape(foils.name(_flipped(s.airfoil.points) if flip else s.airfoil.points)),
            )
        )
    out.append("</Sections>")
    position = (root[0] - 0.25 * right[0].chord, root[1] if fin else 0.0, root[2])
    return "".join(out), position


def _flipped(points: Sequence[Tuple[float, float]]) -> List[Tuple[float, float]]:
    """An airfoil upside down, still in Selig's order (the old lower
    surface now upper, from the trailing edge)."""
    return [(x, -y) for x, y in reversed(points)]


class Flow5Wing(NamedTuple):
    """A wing as flow5 gets it: ``role`` "wing" (built outwards, mirrored
    when symmetric), "fin" (one upright FIN) or "left fin" (the left one
    of a pair); ``fin``: the fin merged into it, from its station ``tip``
    on (the wing's own last)."""

    wing: ConfiguredWing
    role: str
    fin: str = ""
    tip: int = 0


def flow5_wings(wings: Sequence[ConfiguredWing]) -> List[Flow5Wing]:
    """The wings as flow5 gets them (``Flow5Wing``): "wing" (built
    outwards, mirrored when symmetric), "fin" (one upright FIN) or "left
    fin" (the left one of a pair).

    A fin that grows from a wing's tip (a winglet, ``joins``) becomes
    more sections of that wing, from its tip on: flow5 builds a wing
    outwards with a dihedral per panel up to upright, mitres each
    section's foil between its panels, and mirrors the whole wing, so
    the curl and both winglets come out as the part has them (its panels
    exported, test_flight_flow5_real). A FIN mirrored by flow5 mirrors
    about its own root (up and down), and a wing that is not on the
    plane of symmetry is not mirrored to the left: so a free pair of
    fins is two FINs. A second fin on the same tip stays a fin of its
    own (flow5's wing has one tip)."""
    names = {w.name for w in wings}
    joined: Dict[str, ConfiguredWing] = {}
    for w in wings:
        if w.joins in names and w.joins not in joined:
            joined[w.joins] = w
    merged = {f.name for f in joined.values()}
    out: List[Flow5Wing] = []
    for w in wings:
        if w.name in merged:
            continue
        f = joined.get(w.name)
        fin, tip = "", len(w.right) - 1
        if f is not None:
            fin = f.name
            w = ConfiguredWing(
                w.name,
                w.kind,
                w.symmetric,
                w.right + f.right[1:],
                (w.left + f.left[1:]) if w.left is not None and f.left is not None else w.left,
                w.surfaces_right + f.surfaces_right[1:],
                w.surfaces_left + f.surfaces_left[1:],
            )
        if w.kind == "fin":
            right = ConfiguredWing(w.name, w.kind, False, w.right, None, w.surfaces_right, [], w.joins)
            out.append(Flow5Wing(right, "fin"))
            if w.left is not None:
                left = ConfiguredWing(w.name + " left", w.kind, False, w.left, None, w.surfaces_left, [], w.joins)
                out.append(Flow5Wing(left, "left fin"))
        else:
            out.append(Flow5Wing(w, "wing", fin, tip))
    return out


def _along(stations: Sequence[Station], fin: bool) -> List[float]:
    """Each station's span position as flow5 measures it: along the
    quarter-chord line in the y-z plane, from the root."""
    qc = [st.quarter_chord for st in stations]
    out = [0.0]
    for (_, y0, z0), (_, y1, z1) in zip(qc, qc[1:]):
        out.append(out[-1] + math.hypot((y1 - y0) if fin else abs(y1 - y0), z1 - z0))
    return out


def place_loads(loads: Sequence[SpanLoad], aircraft: Aircraft) -> List[SpanLoad]:
    """flow5's strips where they are. Its "y(m)" is the span position
    along the wing from its root (negative on the left), not y: each
    strip gets its real y and z (on the quarter-chord line), and a
    winglet merged into its wing (``flow5_wings``) gets its strips back,
    those out past the wing's tip, as its own wing's."""
    placed = {f.wing.name: f for f in flow5_wings(configure(aircraft, {}))}
    out: List[SpanLoad] = []
    for sl in loads:
        f = placed.get(sl.wing)
        if f is None:
            out.append(sl)
            continue
        fin = f.role != "wing"
        stations = f.wing.right
        span = _along(stations, fin)
        qc = [st.quarter_chord for st in stations]
        parts: Dict[str, SpanLoad] = {}
        name = sl.wing[: -len(" left")] if f.role == "left fin" else sl.wing
        for i, s in enumerate(sl.y):
            a = min(abs(s), span[-1])
            k = max(0, min(len(span) - 2, next((j for j in range(len(span) - 1) if a <= span[j + 1]), len(span) - 2)))
            t = (a - span[k]) / (span[k + 1] - span[k]) if span[k + 1] > span[k] else 0.0
            y = qc[k][1] + t * (qc[k + 1][1] - qc[k][1])
            z = qc[k][2] + t * (qc[k + 1][2] - qc[k][2])
            if s < 0.0 and not fin:
                y = -y
            owner = f.fin if f.fin and a > span[f.tip] + 1e-9 else name
            p = parts.setdefault(owner, SpanLoad([], [], [], [], [], [], owner, []))
            p.y.append(y)
            p.z.append(z)
            for attr in ("reynolds", "cl", "cd_induced", "cd_profile", "chord"):
                vals = getattr(sl, attr)
                if i < len(vals):
                    getattr(p, attr).append(vals[i])
        for p in parts.values():
            existing = next((o for o in out if o.wing == p.wing), None)
            if existing is None:
                out.append(p)
            else:  # a pair of fins: the left's strips with the right's
                for attr in ("y", "z", "reynolds", "cl", "cd_induced", "cd_profile", "chord"):
                    getattr(existing, attr).extend(getattr(p, attr))
    return out


def plane_xml(
    name: str,
    wings: Sequence[ConfiguredWing],
    foils: _Foils,
    chord_panels: Optional[int] = None,
    span_panels: Optional[int] = None,
    min_chord: float = 0.0,
) -> str:
    """An ``xflplane`` file (metres) for configured wings; ``min_chord``:
    no strip shorter than this where a panel can have fewer
    (``strip_count``)."""
    chord_panels = chord_panels or CHORD_PANELS
    span_panels = span_panels or SPAN_PANELS
    parts = []
    has_main = False
    mains = [w for w in wings if w.kind == "main"] or list(wings[:1])
    half = sum(
        math.hypot(b.leading_edge[1] - a.leading_edge[1], b.leading_edge[2] - a.leading_edge[2])
        for a, b in zip(mains[0].right, mains[0].right[1:])
    ) if mains else 0.0
    for w, role, _, _ in flow5_wings(wings):
        kind = _WING_TYPES.get(w.kind, "OTHERWING")
        if kind == "MAINWING":
            if has_main:
                kind = "OTHERWING"
            has_main = True
        fin = role != "wing"
        flip = fin and w.right[0].normal[1] < 0.0
        sections, pos = _sections_xml(w, foils, chord_panels, span_panels, half, fin, flip, min_chord)
        parts.append(
            "<wing><Name>%s</Name><Type>%s</Type><Position>%s, %s, %s</Position>"
            "<Tip_Strips>1</Tip_Strips><Rx_angle>%s</Rx_angle><Ry_angle>0</Ry_angle>"
            "<symmetric>%s</symmetric><Two_Sided>true</Two_Sided>"
            "<Inertia><Mass>0</Mass></Inertia>%s</wing>"
            % (
                escape(w.name),
                kind,
                _f(pos[0]),
                _f(pos[1]),
                _f(pos[2]),
                "-90" if fin else "0",
                "true" if w.mirrored and not fin else "false",
                sections,
            )
        )
    return (
        '<?xml version="1.0" encoding="UTF-8"?>\n<!DOCTYPE flow5>\n<xflplane version="1.0">\n'
        "<Units><length_unit_to_meter>1</length_unit_to_meter><mass_unit_to_kg>1</mass_unit_to_kg></Units>\n"
        "<Plane><Name>%s</Name>\n%s\n</Plane>\n</xflplane>\n" % (escape(name), "\n".join(parts))
    )


def polar_xml(
    name: str,
    plane: str,
    kind: str,
    aircraft: Aircraft,
    ref: Reference,
    air: Air,
    viscous: bool,
    speed: Optional[float] = None,
    method: str = "VLM2",
    ncrit: float = 9.0,
) -> str:
    """An ``xflPlanePolar``. ``kind``: FIXEDSPEEDPOLAR, FIXEDLIFTPOLAR or
    STABILITYPOLAR. The moments are about the centre of gravity of
    ``aircraft.mass`` (flow5 takes the polar's inertia, not the plane's)."""
    m = aircraft.mass
    if m is None:
        mass, cg, inertia = 1.0, (0.0, 0.0, 0.0), (0.0, 0.0, 0.0, 0.0)
    else:
        mass, cg, inertia = m.mass, m.cg, m.inertia
    visc = (
        "<Viscous_Analysis><Is_Viscous_Analysis>%s</Is_Viscous_Analysis><From_CL>false</From_CL>"
        "<XFoil_OnTheFly>true</XFoil_OnTheFly><NCrit>%s</NCrit><XTrTop>1</XTrTop><XTrBot>1</XTrBot>"
        "<TransAtHinge>false</TransAtHinge></Viscous_Analysis>" % ("true" if viscous else "false", _f(ncrit))
    )
    return (
        '<?xml version="1.0" encoding="UTF-8"?>\n<!DOCTYPE flow5>\n<xflPlanePolar version="1.0">\n'
        "<Units><length_unit_to_meter>1</length_unit_to_meter><area_unit_to_m2>1</area_unit_to_m2>"
        "<mass_unit_to_kg>1</mass_unit_to_kg><speed_unit_to_ms>1</speed_unit_to_ms>"
        "<inertia_unit_to_kgm2>1</inertia_unit_to_kgm2></Units>\n"
        "<Polar><Polar_Name>%s</Polar_Name><Plane_Name>%s</Plane_Name><Type>%s</Type><Method>%s</Method>"
        "<Include_Fuse_Moments>true</Include_Fuse_Moments><Thin_Surfaces>true</Thin_Surfaces>"
        "<Ground_Effect>false</Ground_Effect><Ground_Height>0</Ground_Height>"
        "<Reference_Dimensions><Reference_Dimensions>CUSTOM</Reference_Dimensions>"
        "<Reference_Area>%s</Reference_Area><Reference_Span_Length>%s</Reference_Span_Length>"
        "<Reference_Chord_Length>%s</Reference_Chord_Length><Include_Other_Wing_Area>false</Include_Other_Wing_Area>"
        "</Reference_Dimensions>"
        "<Fluid><Viscosity>%s</Viscosity><Density>%s</Density></Fluid>%s"
        "<Use_plane_inertia>false</Use_plane_inertia>"
        "<Inertia><Mass>%s</Mass><CoG>%s, %s, %s</CoG><CoG_Ixx>%s</CoG_Ixx><CoG_Iyy>%s</CoG_Iyy>"
        "<CoG_Izz>%s</CoG_Izz><CoG_Ixz>%s</CoG_Ixz></Inertia>"
        "<Fixed_Velocity>%s</Fixed_Velocity></Polar>\n</xflPlanePolar>\n"
        % (
            escape(name),
            escape(plane),
            kind,
            method,
            _f(ref.area),
            _f(ref.span),
            _f(ref.chord),
            _f(air.viscosity),
            _f(air.density),
            visc,
            _f(mass),
            _f(cg[0]),
            _f(cg[1]),
            _f(cg[2]),
            _f(inertia[0]),
            _f(inertia[1]),
            _f(inertia[2]),
            _f(inertia[3]),
            _f(speed if speed else 10.0),
        )
    )


def _ranges(alphas: Sequence[float]) -> List[Tuple[float, float, float]]:
    """Angles as flow5's (min, max, step) ranges: one when evenly
    spaced, else one per angle."""
    a = sorted(set(round(v, 6) for v in alphas))
    if len(a) == 1:
        return [(a[0], a[0], 1.0)]
    step = a[1] - a[0]
    if all(abs((b - c) - step) < 1e-6 for c, b in zip(a, a[1:])):
        return [(a[0], a[-1], step)]
    return [(v, v, 1.0) for v in a]


def script_xml(
    folder: str,
    project: str,
    foils: Sequence[str],
    plane: str,
    polar: str,
    alphas: Sequence[float],
    stability: bool,
    threads: int = 2,
    export_mesh: bool = False,
) -> str:
    """The ``xflscript`` for one plane and one polar. ``export_mesh``:
    flow5 also writes the panels it made as STL (``out/<project>/STL/``),
    to check the geometry it built."""
    ranges = "".join(
        "<%s>%s, %s, %s</%s>" % (tag, _f(lo), _f(hi), _f(step), tag)
        for lo, hi, step in (_ranges(alphas) if not stability else [(0.0, 0.0, 1.0)])
        for tag in (("T7_Range",) if stability else ("T12_Range",))
    )
    return (
        '<?xml version="1.0" encoding="UTF-8"?>\n<!DOCTYPE XFL_SCRIPT>\n<xflscript version="1.0">\n'
        "<Metadata><Make_project_file>false</Make_project_file><project_file_name>%s</project_file_name>"
        "<Polar_text_output_format>CSV</Polar_text_output_format>"
        "<Directories><output_dir>%s</output_dir><plane_definition_xml_dir>%s</plane_definition_xml_dir>"
        "<plane_analysis_xml_dir>%s</plane_analysis_xml_dir><foil_files_dir>%s</foil_files_dir>"
        "<recursive_scan>false</recursive_scan></Directories>"
        "<MultiThreading><Allow_Multithreading>true</Allow_Multithreading><Thread_Priority>Low</Thread_Priority>"
        "<Max_threads>%d</Max_threads></MultiThreading><Double_Precision>true</Double_Precision></Metadata>\n"
        "<Plane_Analysis><Plane_Analysis_Output><make_polars_text_file>true</make_polars_text_file>"
        "<make_oppoints>true</make_oppoints><make_oppoints_text_file>true</make_oppoints_text_file>"
        "<export_stl_mesh>%s</export_stl_mesh></Plane_Analysis_Output>"
        "<Foil_Dat_Files>%s</Foil_Dat_Files>"
        "<Plane_Definition_Files><Plane_File_Name>%s</Plane_File_Name></Plane_Definition_Files>"
        "<Plane_Analysis_Files><Analysis_File_Name>%s</Analysis_File_Name></Plane_Analysis_Files>"
        "<Plane_Analysis_Data>%s</Plane_Analysis_Data></Plane_Analysis>\n</xflscript>\n"
        % (
            escape(project),
            escape(os.path.join(folder, "out")),
            escape(folder),
            escape(folder),
            escape(folder),
            threads,
            "true" if export_mesh else "false",
            "".join("<Foil_File_Name>%s</Foil_File_Name>" % escape(os.path.basename(f)) for f in foils),
            escape(plane),
            escape(polar),
            ranges,
        )
    )


def write_case(
    case: Case,
    aircraft: Aircraft,
    air: Air,
    folder: str,
    ref: Optional[Reference] = None,
    export_mesh: bool = False,
    without_fins: bool = False,
) -> str:
    """Write everything flow5 needs for one case into ``folder`` (made
    afresh) and return the script's path. The plane is named "plane", the
    polar "polar", so the outputs are at ``out/run/plane/polar*``. What
    flow5 is not given of the aircraft for XFoil's sake, whose drag is a
    flat plate's, is in ``flat_plates.json`` (``flat_plate_drag``);
    ``without_fins``: a viscous polar of the wings alone (``Flow5._fill``)."""
    if os.path.isdir(folder):
        shutil.rmtree(folder)
    os.makedirs(folder)
    ref = ref or aircraft.reference or reference(aircraft)
    foils = _Foils(folder)
    # the sections as XFoil can settle them, pointed tips ended where it
    # still can, the same for every case; a viscous polar without the plate
    # fins (``plate_fins``) or, filling angles in, without any (``_fill``)
    copy = xfoil_copy(aircraft)[0]
    plates: List[str] = []
    if isinstance(case, PolarCase) and case.viscous:
        plates = [w.name for w in copy.wings if w.kind == "fin"] if without_fins else plate_fins(copy)
        copy = Aircraft(copy.name, [w for w in copy.wings if w.name not in plates], copy.controls, copy.bodies,
                        copy.mass, copy.reference)
    wings, pieces = clip_tips(configure(copy, case.inputs), TIP_RE * air.viscosity / slowest(aircraft, ref, air))
    with open(os.path.join(folder, "flat_plates.json"), "w", encoding="utf-8") as f:
        json.dump(pieces + fin_pieces(aircraft, plates), f)
    # careful: twice the strips along the span (the chord's 40 are
    # converged enough for the moment; see CHORD_PANELS)
    span = SPAN_PANELS * (2 if case.detail == "careful" else 1)
    with open(os.path.join(folder, "plane.xml"), "w", encoding="utf-8") as f:
        f.write(plane_xml("plane", wings, foils, span_panels=span, min_chord=min_chord(aircraft, ref, air)))
    stability = isinstance(case, StabilityCase)
    if stability:
        kind, speed = "STABILITYPOLAR", None
    elif case.speed:
        kind, speed = "FIXEDSPEEDPOLAR", case.speed
    else:
        kind, speed = "FIXEDLIFTPOLAR", None
    if (stability or speed is None) and aircraft.mass is None:
        raise ValueError("level flight and stability need the aircraft's mass")
    with open(os.path.join(folder, "polar.xml"), "w", encoding="utf-8") as f:
        f.write(polar_xml("polar", "plane", kind, aircraft, ref, air, case.viscous, speed))
    alphas = [] if stability else case.alphas
    script = os.path.join(folder, "script.xml")
    with open(script, "w", encoding="utf-8") as f:
        f.write(
            script_xml(folder, "run", foils.files, "plane.xml", "polar.xml", alphas, stability, export_mesh=export_mesh)
        )
    return script


# ------------------------------------------------------------------ reading


_NUMBER = re.compile(r"^[-+]?(\d+\.?\d*|\.\d+)([eE][-+]?\d+)?$|^[-+]?(inf|nan)$", re.I)


def _numbers(line: str) -> Optional[List[float]]:
    words = line.split()
    if not words or not all(_NUMBER.match(w) for w in words):
        return None
    return [float(w) for w in words]


def _header(line: str) -> List[str]:
    return [h for h in re.split(r"\s{2,}", line.strip()) if h]


def _read(path: str) -> List[str]:
    with open(path, "r", encoding="utf-8", errors="replace") as f:
        return f.read().splitlines()


def parse_polar(path: str) -> List[Dict[str, float]]:
    """A polar text file's rows, each a dict by flow5's column names."""
    lines = _read(path)
    rows: List[Dict[str, float]] = []
    header: Optional[List[str]] = None
    for line in lines:
        nums = _numbers(line)
        if nums is None:
            h = _header(line)
            if len(h) > 5 and "CL" in h:
                header = h
            continue
        if header and len(nums) == len(header):
            rows.append(dict(zip(header, nums)))
    return rows


def parse_operating_point(path: str) -> Dict[str, object]:
    """An operating point's text file: its blocks of (headers, values)
    merged into ``values`` by name, and its tables (one per wing: the
    strips along the span) into ``tables[wing] = [row dicts]``."""
    lines = [l for l in _read(path)]
    values: Dict[str, float] = {}
    tables: Dict[str, List[Dict[str, float]]] = {}
    i = 0
    title: List[str] = []
    while i < len(lines):
        line = lines[i]
        if not line.strip():
            i += 1
            continue
        if _numbers(line) is None:
            h = _header(line)
            # the next non-blank line(s)
            j = i + 1
            while j < len(lines) and not lines[j].strip():
                j += 1
            rows = []
            k = j
            while k < len(lines) and _numbers(lines[k]) is not None and len(_numbers(lines[k]) or []) == len(h):
                rows.append(dict(zip(h, _numbers(lines[k]) or [])))
                k += 1
            if len(h) > 1 and rows:
                if len(rows) == 1 and "y(m)" not in h:
                    values.update(rows[0])
                else:
                    wing = title[-1] if title else "wing"
                    tables[wing] = rows
                i = k
                continue
            title.append(line.strip())
        i += 1
    return {"values": values, "tables": tables}


_COMPLEX = re.compile(r"([-+]?[\d.]+(?:e[-+]?\d+)?)\s*\+\s*([-+]?[\d.]+(?:e[-+]?\d+)?)i", re.I)


def parse_eigenvalues(log: str) -> List[complex]:
    """The eigenvalues a stability run prints ("Eigenvalue: a + bi | ..."),
    in the order printed (longitudinal four, then lateral four)."""
    out: List[complex] = []
    for line in log.splitlines():
        if "Eigenvalue" in line:
            for re_, im in _COMPLEX.findall(line):
                out.append(complex(float(re_), float(im)))
    return out


def _span_loads(tables: Dict[str, List[Dict[str, float]]]) -> List[SpanLoad]:
    out = []
    for wing, rows in tables.items():
        out.append(
            SpanLoad(
                y=[r.get("y(m)", 0.0) for r in rows],
                reynolds=[r.get("Re", 0.0) for r in rows],
                cl=[r.get("Cl", 0.0) for r in rows],
                cd_induced=[r.get("Cd_i", 0.0) for r in rows],
                cd_profile=[r.get("Cd_v", 0.0) for r in rows],
                wing=wing,
            )
        )
    return out


def _point(row: Dict[str, float]) -> PolarPoint:
    def g(*names: str) -> float:
        for n in names:
            if n in row:
                return row[n]
        return 0.0

    return PolarPoint(
        alpha=g("α (°)", "alpha"),
        beta=g("β (°)", "beta"),
        speed=g("V (m/s)", "VInf(m/s)"),
        CL=g("CL"),
        CD=g("CD"),
        CD_induced=g("CD_induced"),
        CD_profile=g("CD_viscous"),
        CY=g("CY"),
        # flow5's polars give roll and yaw about its own x (back) and z
        # (up): a right roll and a nose-right yaw are negative there
        Cl=-g("Cl"),
        Cm=g("Cm"),
        Cn=-g("Cn"),
    )


# flow5's stability derivatives to the app's names and signs (its
# "CLa" and "CLq" are along its Z, which points down: minus the lift's).
_DERIVATIVES = {
    "CLa": ("CL_a", -1.0),
    "Cma": ("Cm_a", 1.0),
    "CLq": ("CL_q", -1.0),
    "Cmq": ("Cm_q", 1.0),
    "CXa": ("CX_a", 1.0),
    "CXu": ("CX_u", 1.0),
    "CZu": ("CZ_u", 1.0),
    "Cmu": ("Cm_u", 1.0),
    "CXq": ("CX_q", 1.0),
    "CYb": ("CY_b", 1.0),
    "CYp": ("CY_p", 1.0),
    "CYr": ("CY_r", 1.0),
    "Clb": ("Cl_b", 1.0),
    "Clp": ("Cl_p", 1.0),
    "Clr": ("Cl_r", 1.0),
    "Cnb": ("Cn_b", 1.0),
    "Cnp": ("Cn_p", 1.0),
    "Cnr": ("Cn_r", 1.0),
}


def derivatives_from(values: Dict[str, float]) -> Derivatives:
    out = {}
    for theirs, (ours, sign) in _DERIVATIVES.items():
        if theirs in values:
            out[ours] = sign * values[theirs]
    return Derivatives(out)


def read_polar_case(key: str, folder: str) -> PolarResult:
    """A polar case's results from its folder (``write_case``'s)."""
    base = os.path.join(folder, "out", "run", "plane")
    files = glob.glob(os.path.join(base, "polar.*"))
    result = PolarResult(key)
    if not files:
        result.error = _failure(folder) or "the analysis gave no results"
        return result
    rows = parse_polar(files[0])
    result.points = sorted((_point(r) for r in rows), key=lambda p: p.alpha)
    nps = [r.get("XNP (m)") for r in rows if r.get("XNP (m)")]
    if nps:
        result.neutral_point = nps[-1]
    for path in sorted(glob.glob(os.path.join(base, "polar", "*"))):
        opp = parse_operating_point(path)
        a = opp["values"].get("α")  # type: ignore[union-attr]
        if a is None:
            continue
        result.span_loads[round(float(a), 6)] = _span_loads(opp["tables"])  # type: ignore[arg-type]
    if not result.points:
        result.error = _failure(folder) or "no angle of attack could be solved"
    return result


def read_stability_case(key: str, folder: str) -> StabilityResult:
    base = os.path.join(folder, "out", "run", "plane")
    result = StabilityResult(key)
    opps = sorted(glob.glob(os.path.join(base, "polar", "*")))
    log = ""
    try:
        with open(os.path.join(folder, "flow5.log"), "r", encoding="utf-8", errors="replace") as f:
            log = f.read()
    except OSError:
        pass
    result.eigenvalues = parse_eigenvalues(log)
    if not opps:
        result.error = _failure(folder) or "the aircraft could not be trimmed"
        return result
    opp = parse_operating_point(opps[0])
    v = opp["values"]  # type: ignore[assignment]
    # CX: the drag (inviscid and viscous) along the wind
    result.trim = Trim(
        alpha=v.get("α", 0.0),  # type: ignore[union-attr]
        speed=v.get("VInf(m/s)", 0.0),  # type: ignore[union-attr]
        CL=v.get("CL", 0.0),  # type: ignore[union-attr]
        CD=v.get("CX", 0.0),  # type: ignore[union-attr]
    )
    result.derivatives = derivatives_from(v)  # type: ignore[arg-type]
    if v.get("NP.x(m)"):  # type: ignore[union-attr]
        result.neutral_point = v["NP.x(m)"]  # type: ignore[index]
    result.span_loads = _span_loads(opp["tables"])  # type: ignore[arg-type]
    return result


# What flow5 logs when something goes wrong (7.54): "error: reference
# area is 0m2", "...error reading the file", "Singular Matrix....
# Aborting", "is outside the flight envelope", "unconverged"; but also
# "Script imported, no parsing error" when all is well.
_FAILURES = re.compile(r"\berror\b|abort|failed|outside the flight envelope|unconverged|could not", re.I)
_FINE = re.compile(r"no parsing error|errors encountered", re.I)


_ANGLE = re.compile(r"α=\s*([-+]?[\d.]+)°")
_PROCESSING = re.compile(r"Processing (.+?):\s*\d+ surfaces")
_STRIP = re.compile(r"span pos\.\s*([-+]?[\d.]+)\s*m,\s*Cl=\s*([-+]?[\d.eE+-]+),\s*Re=\s*([\d.eE+]+)")


def angle_trouble(log: str) -> Dict[float, Dict[str, object]]:
    """What flow5's log says went wrong at each angle of a polar: ``{angle:
    {"no_lift": bool, "strips": [(span position, local lift, Reynolds
    number), ...], "where": [(flow5's wing, span position, lift, Reynolds
    number), ...]}}``, the strips XFoil could not settle ("OTF failures")
    or the angle refused for want of lift in level flight."""
    out: Dict[float, Dict[str, object]] = {}
    here: Optional[Dict[str, object]] = None
    wing = ""
    for line in log.splitlines():
        m = _ANGLE.search(line)
        if m:
            here = out.setdefault(round(float(m.group(1)), 6), {"no_lift": False, "strips": [], "where": []})
            continue
        if here is None:
            continue
        if "negative lift" in line:
            here["no_lift"] = True
        w = _PROCESSING.search(line)
        if w:
            wing = w.group(1).strip()
        m = _STRIP.search(line)
        if m:
            strip = (float(m.group(1)), float(m.group(2)), float(m.group(3)))
            here["strips"].append(strip)  # type: ignore[union-attr]
            here["where"].append((wing,) + strip)  # type: ignore[union-attr]
    return out


def _sig(v: float) -> str:
    """A Reynolds number in words' figures: 3e4, 2.5e5."""
    e = int(math.floor(math.log10(v))) if v > 0 else 0
    m = v / 10 ** e
    return ("%de%d" % (round(m), e)) if abs(m - round(m)) < 0.05 else ("%.1fe%d" % (m, e))


def why_skipped(log: str, skipped: Sequence[float]) -> str:
    """Why flow5 dropped ``skipped`` angles, in plain words, from its
    log (``angle_trouble``): no level speed (no lift), or the strips XFoil
    could not settle there, with their lift and Reynolds numbers."""
    trouble = angle_trouble(log)
    no_lift, xfoil, other = [], [], []
    strips: List[Tuple[float, float, float]] = []
    for a in skipped:
        t = trouble.get(round(a, 6))
        if t and t["no_lift"]:
            no_lift.append(a)
        elif t and t["strips"]:
            xfoil.append(a)
            strips += t["strips"]  # type: ignore[arg-type]
        else:
            other.append(a)
    parts = []
    if no_lift:
        parts.append("%s: not enough lift to fly level" % _degrees(no_lift))
    if xfoil:
        cls = [abs(c) for _, c, _ in strips]
        res = [r for _, _, r in strips]
        side = "near the stall" if min(cls) > 0.6 else ("at little lift" if max(cls) < 0.3 else "")
        parts.append(("%s: XFoil could not solve the boundary layer on %d strip%s%s "
                      "(local lift %.2f to %.2f, Reynolds numbers %s to %s), and flow5 "
                      "leaves out an angle if any strip fails")
                     % (_degrees(xfoil), len(strips), "" if len(strips) == 1 else "s",
                        (", " + side) if side else "", min(cls), max(cls), _sig(min(res)), _sig(max(res))))
    if other:
        parts.append("%s: no reason given" % _degrees(other))
    return "; ".join(parts)


def _degrees(angles: Sequence[float]) -> str:
    return ", ".join("%g°" % a for a in angles)


def _read_text(path: str) -> str:
    try:
        with open(path, "r", encoding="utf-8", errors="replace") as f:
            return f.read()
    except OSError:
        return ""


def _failure(folder: str) -> str:
    """The first error flow5 logged, in its words (for the run's details)."""
    try:
        with open(os.path.join(folder, "flow5.log"), "r", encoding="utf-8", errors="replace") as f:
            for line in f:
                if _FAILURES.search(line) and not _FINE.search(line) and not line.startswith("$ "):
                    return line.strip()
    except OSError:
        pass
    return ""


# ------------------------------------------------------------------- engine


class Flow5(Engine):
    """flow5 found on this computer."""

    name = "flow5"

    def __init__(self, binary: str, version: str = "", processes: int = 2,
                 timeout: Optional[Dict[str, float]] = None):
        self.binary = binary
        self.version = version or _version_of(binary)
        self.processes = max(1, processes)
        self.timeout = dict(timeout or TIMEOUT)

    def __repr__(self) -> str:
        return "Flow5(%r, %r)" % (self.binary, self.version)

    @staticmethod
    def locate() -> "Optional[Flow5]":
        """``CAD_FLOW5`` (the binary or the .app; a wrong one is not
        replaced by another), else the Applications folders, else
        ``flow5`` on PATH. None when there is none."""
        override = os.environ.get("CAD_FLOW5")
        if override:
            path = _app_binary(override)
            return Flow5(path) if _executable(path) else None
        for path in _APPS:
            if _executable(path):
                return Flow5(path)
        on_path = shutil.which("flow5")
        if on_path:
            return Flow5(on_path)
        return None

    @staticmethod
    def require() -> "Flow5":
        found = Flow5.locate()
        if found is None:
            raise EngineMissing(MISSING_MESSAGE)
        return found

    def _bundle(self) -> Optional[str]:
        """The .app the binary is in, when it is in one (macOS)."""
        parts = os.path.realpath(self.binary).split(os.sep)
        for i in range(len(parts) - 1, 0, -1):
            if parts[i].endswith(".app"):
                return os.sep.join(parts[: i + 1])
        return None

    def command(self, script: str, folder: str) -> Tuple[List[str], List[str]]:
        """How to start flow5 on ``script``, and the files its output goes
        to besides the log.

        flow5 is a GUI program that runs a script and quits: started
        directly on macOS it registers as a foreground app (a Dock icon,
        its window made before the script runs). Through LaunchServices
        (``open -g -j -n -W``) it starts hidden and in the background, a
        new instance each time (a flow5 the user has open is left alone),
        and ``open`` waits for it; its output goes to files (``-o``,
        ``--stderr``). It is launched through ``launcher``, a bundle that
        says it is background only, with Qt told not to make it a
        foreground app (``NO_TRANSFORM``): it never shows in the Dock
        (``lsappinfo``: type BackgroundOnly). Without a
        launcher, flow5.app itself. Elsewhere, or with
        CAD_FLOW5_LAUNCH=direct, the binary runs as is."""
        app = self._bundle()
        if sys.platform == "darwin" and app and os.environ.get("CAD_FLOW5_LAUNCH") != "direct":
            out = os.path.join(folder, "flow5.out")
            err = os.path.join(folder, "flow5.err")
            argv = ["/usr/bin/open", "-g", "-j", "-n", "-W", "-o", out, "--stderr", err]
            argv += ["--env", NO_TRANSFORM + "=1", "-a", launcher(app) or app]
            argv += ["--args", "-p", "-s", script]
            return argv, [out, err]
        return [self.binary, "-p", "-s", script], []

    def run_one(
        self, case: Case, aircraft: Aircraft, air: Air, folder: str, cancel: Optional[threading.Event] = None,
        without_fins: bool = False, lost: int = 0,
    ) -> Result:
        """One case in ``folder``: write, run flow5, read. A run longer
        than ``timeout`` (by the case's Detail) is stopped, and the case
        fails saying so; a cancel raises ``Cancelled``. A stability run
        whose log lost its eigenvalues is run again (``LOST_LOG_RETRIES``;
        ``lost``: how many times so far)."""
        if isinstance(case, StabilityCase) and case.hold_lift:
            return StabilityResult(case.key, error=("flow5 can only trim with control "
                                                    "surfaces, and there are none. The "
                                                    "stability needs AVL or the built-in "
                                                    "estimate."))
        script = write_case(case, aircraft, air, folder, without_fins=without_fins)
        log = os.path.join(folder, "flow5.log")
        env = dict(os.environ)
        cancel = cancel or threading.Event()
        argv, outputs = self.command(script, folder)
        limit = self.timeout.get(case.detail, max(self.timeout.values()))
        stop = threading.Event()
        done = threading.Event()
        late = [False]

        def watch() -> None:
            deadline = time.monotonic() + limit
            while not done.wait(0.1):
                if cancel.is_set():
                    stop.set()
                    return
                if time.monotonic() > deadline:
                    late[0] = True
                    stop.set()
                    return

        watcher = threading.Thread(target=watch, name="flow5-watch", daemon=True)
        watcher.start()
        t0 = time.monotonic()
        try:
            run_program(argv, folder, env, log, stop)
        except Cancelled:
            # ``open`` does not own the flow5 it started
            _kill_running(script)
            if not late[0] or cancel.is_set():
                raise
        finally:
            done.set()
            watcher.join()
            with open(log, "a", encoding="utf-8", errors="replace") as f:
                for path in outputs:
                    try:
                        with open(path, "r", encoding="utf-8", errors="replace") as part:
                            f.write(part.read())
                    except OSError:
                        pass
        elapsed = time.monotonic() - t0
        with open(os.path.join(folder, "seconds"), "w") as f:
            f.write("%.3f\n" % elapsed)
        overdue = (("flow5 was stopped after %d s, because XFoil kept retrying a strip "
                    "it could not solve") % round(limit)) if late[0] else ""
        if isinstance(case, StabilityCase):
            st = read_stability_case(case.key, folder) if not late[0] else StabilityResult(case.key)
            if (st.derivatives is not None and not st.eigenvalues and lost < LOST_LOG_RETRIES
                    and "eigenthings" not in _read_text(log).lower()):
                # flow5 dropped the end of its log, eigenvalues and all
                # (``write_case`` writes the folder anew)
                return self.run_one(case, aircraft, air, folder, cancel, without_fins, lost=lost + 1)
            st.span_loads = place_loads(st.span_loads, aircraft)
            if overdue:
                st.error = overdue
            return st
        result = read_polar_case(case.key, folder) if not late[0] else PolarResult(case.key)
        result.span_loads = {a: place_loads(loads, aircraft) for a, loads in result.span_loads.items()}
        if case.viscous:
            # what flow5 was not given for XFoil's sake: pointed tips
            # (``clip_tips``), plate fins (``plate_fins``)
            pieces = json.loads(_read_text(os.path.join(folder, "flat_plates.json")) or "[]")
            ref = aircraft.reference or reference(aircraft)
            for p in result.points:
                extra = flat_plate_drag(pieces, p.speed, ref, air)
                p.CD += extra
                p.CD_profile += extra
        got = [p.alpha for p in result.points]
        result.skipped = [a for a in case.alphas if not any(abs(a - g) < 1e-6 for g in got)]
        if overdue:
            result.error = overdue
            return result
        if result.skipped and case.viscous and not without_fins:
            self._fill(case, aircraft, air, folder, result, _read_text(log), cancel)
        if result.skipped:
            result.skipped_why = why_skipped(_read_text(log), result.skipped)
        return result

    def _fill(self, case: PolarCase, aircraft: Aircraft, air: Air, folder: str, result: PolarResult, log: str,
              cancel: threading.Event) -> None:
        """The angles of a viscous polar flow5 dropped because XFoil did
        not settle a strip there, filled in where that can be done well. Each takes flow5's own lift, moments and
        induced drag there (its lattice's, which XFoil does not change: an
        inviscid run), and for the profile drag:

        - where only fins' strips failed (a winglet at Reynolds numbers of
          3e4 near the stall, while the wing settles), the wings' own from a
          viscous run without the fins, and the fins' a flat plate's;
        - else, below the highest angle solved, the solved angles' at the
          same lift (straight between them; below them the least lift's
          held: near no lift it hardly changes, and XFoil fails there on a
          strip or two whose nose the flow turns sharply round).

        Angles past the highest solved where the wing's own strips failed
        (towards the stall) stay dropped."""
        trouble = angle_trouble(log)
        fins = self._fin_strips(aircraft)
        by_wing: List[float] = []
        by_fins: List[float] = []
        hi = max((p.alpha for p in result.points), default=None)
        for a in result.skipped:
            t = trouble.get(round(a, 6)) or {}
            if t.get("no_lift") or not t.get("strips"):
                continue
            if all(fins(w, s) for w, s, _, _ in t.get("where", [])):  # type: ignore[union-attr]
                by_fins.append(a)
            elif hi is not None and a < hi:
                by_wing.append(a)
        gaps = sorted(by_wing + by_fins)
        if not gaps:
            return
        inviscid = PolarCase(case.key + " filled", gaps, case.speed, case.inputs, case.beta, False, case.detail)
        got = self.run_one(inviscid, aircraft, air, os.path.join(folder, "fill"), cancel)
        if not isinstance(got, PolarResult) or got.error:
            return
        wings_alone: Dict[float, PolarPoint] = {}
        if by_fins:
            alone = PolarCase(case.key + " wings", by_fins, case.speed, case.inputs, case.beta, True, case.detail)
            r = self.run_one(alone, aircraft, air, os.path.join(folder, "wings"), cancel, without_fins=True)
            if isinstance(r, PolarResult):
                wings_alone = {round(p.alpha, 6): p for p in r.points}
        solved = sorted(result.points, key=lambda p: p.CL)
        filled = []
        for p in got.points:
            key = round(p.alpha, 6)
            if any(abs(p.alpha - a) < 1e-6 for a in by_fins):
                w = wings_alone.get(key)
                if w is None:
                    continue
                # its fins' flat plates are in it already (``flat_plates.json``)
                cdp = w.CD_profile
            else:
                pairs = [(a, b) for a, b in zip(solved, solved[1:]) if a.CL <= p.CL <= b.CL and b.CL > a.CL]
                if pairs:
                    a, b = pairs[0]
                    t = (p.CL - a.CL) / (b.CL - a.CL)
                    cdp = a.CD_profile + t * (b.CD_profile - a.CD_profile)
                elif solved and p.CL < solved[0].CL:
                    cdp = solved[0].CD_profile
                else:
                    continue
            result.points.append(PolarPoint(p.alpha, p.speed, p.CL, p.CD_induced + cdp, p.Cm, p.CD_induced, cdp,
                                            p.CY, p.Cl, p.Cn, p.beta))
            filled.append(p.alpha)
        result.points.sort(key=lambda p: p.alpha)
        result.filled = sorted(filled)
        result.filled_fins = sorted(a for a in filled if any(abs(a - b) < 1e-6 for b in by_fins))
        result.skipped = [a for a in result.skipped if not any(abs(a - f) < 1e-6 for f in filled)]

    @staticmethod
    def _fin_strips(aircraft: Aircraft):
        """Whether a strip flow5 names (its wing, its span position) is a
        fin's: a fin of its own, or a winglet flow5 was given as more of
        its wing (``flow5_wings``), out past that wing's tip."""
        placed = {f.wing.name: f for f in flow5_wings(configure(aircraft, {}))}

        def is_fin(wing: str, s: float) -> bool:
            f = placed.get(wing)
            if f is None:
                return False
            if f.role != "wing":
                return True
            if not f.fin:
                return False
            span = _along(f.wing.right, False)
            return abs(s) > span[f.tip] + 1e-9

        return is_fin

    def limitations(self, aircraft: Aircraft) -> List[str]:
        notes = list(xfoil_copy(aircraft)[1])
        ref = aircraft.reference or reference(aircraft)
        small = small_strips(aircraft, ref, Air())
        if small:
            notes.append(
                ("XFoil cannot solve the smallest chords of %s at the slowest speed, "
                 "where the Reynolds number is under %s. These chords use the drag of "
                 "the strips beside them.") % (_names(small)[4:] if len(small) == 1 else _names(small), _sig(RE_MIN)))
        clipped, share = clipped_tips(aircraft, ref, Air())
        if clipped:
            notes.append(
                ("The tips of %s come to a point, where the chords are too small for "
                 "XFoil. flow5 leaves out the last %.1f%% of the area. Its drag is that "
                 "of a flat plate, and its lift is not in the polar.") % (clipped[0] if len(clipped) == 1 else
                                                                       _names(clipped), 100.0 * share))
        if aircraft.bodies:
            notes.append(
                ("The quick analysis leaves out %s, because %s cannot send bodies to "
                 "flow5 yet. The wind tunnel includes them.")
                % (_names([b.name for b in aircraft.bodies]), wire.APP)
            )
        return notes

    def rough_modes(self, aircraft: Aircraft) -> Dict[str, str]:
        # its rotary cross derivatives are wrong: Cl_r's sign, Cn_p and
        # Cn_r nil, Cn_b nil on a swept wing
        why = (
            ("Calculated from the stability derivatives of flow5, whose yaw terms are "
             "wrong in version 7.54. Do not rely on these values. Install AVL to get "
             "correct ones.")
        )
        return {"dutch roll": why, "spiral": why}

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
                    r = self.run_one(case, aircraft, air, os.path.join(workdir, _safe(case.key)), cancel)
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
        threads = [threading.Thread(target=worker, name="flow5-%d" % i, daemon=True) for i in range(count)]
        for t in threads:
            t.start()
        for t in threads:
            t.join()
        if errors:
            raise errors[0]
        return results


def _kill_running(script: str, grace: float = 2.0) -> None:
    """Stop any flow5 running ``script`` (found by its command line: one
    started through ``open`` is not our child)."""

    def find() -> List[int]:
        try:
            out = subprocess.run(
                ["/bin/ps", "-A", "-o", "pid=,command="], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=10
            ).stdout.decode("utf-8", "replace")
        except (OSError, subprocess.SubprocessError):
            return []
        pids = []
        for line in out.splitlines():
            pid, _, cmd = line.strip().partition(" ")
            if script in cmd and "flow5" in cmd and not cmd.startswith("/usr/bin/open"):
                try:
                    pids.append(int(pid))
                except ValueError:
                    pass
        return pids

    for sig in (signal.SIGTERM, signal.SIGKILL):
        pids = find()
        if not pids:
            return
        for pid in pids:
            try:
                os.kill(pid, sig)
            except OSError:
                pass
        deadline = time.monotonic() + grace
        while time.monotonic() < deadline and find():
            time.sleep(0.05)


def _names(names: Sequence[str]) -> str:
    names = list(names)
    if len(names) == 1:
        return "the " + names[0]
    return ", ".join(names[:-1]) + " and " + names[-1]


def _safe(key: str) -> str:
    return re.sub(r"[^A-Za-z0-9_.-]", "_", key) or "case"
