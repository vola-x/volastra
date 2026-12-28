"""One flow study, from the part to its results: the stages and their progress.

Responsibilities: write the case, run OpenFOAM's programs in order (the
part's sharp edges, the tunnel's background mesh, the mesh round the part,
the initial flow, the solver), turn what they print into progress events
in plain words, stop the solver when the coefficients have settled, and
read the results. Cancellable at any moment (``foam.run_program``).

Stages and the overall fraction they cover: meshing 0-0.30, solving
0.30-0.95 (by iteration over the maximum), sampling 0.95-1.

Parallel: every program that can runs on ``Layout.processors`` ranks: by
default half the machine's cores, at most 4 (``case.default_processors``;
``CAD_FLOW_PROCESSORS`` or the ``processors`` argument says
otherwise), so that app stays usable while a study runs. Measured on
the 100 mm cube at Coarse (130k cells, 150 iterations, M2 Max with 8
performance and 4 efficiency cores, busy with other work, load 45-50):
1 rank 39 s, 2 ranks 22 s, 4 ranks 29 s; earlier, at a lighter load,
4 ranks 25 s, 8 ranks 14 s, 12 ranks 34 s (the efficiency cores hold
every rank back). Whole Coarse runs on 4 ranks take about a minute.
The ranks' outputs are never put back together into one mesh: everything
we keep comes from function objects, which gather onto the first rank.
"""

from __future__ import annotations

import os
import re
import shutil
import threading
import time
from typing import Callable, Dict, List, Optional

import wire

from .case import Layout, Setup, install_fields, layout, set_stop, write_case
from .convergence import settled
from .foam import MISSING_MESSAGE, Cancelled, Foam, RunFailed, run_program, usable_folder
from .geometry import PartMesh
from .results import DatTail, Results, collect

#: In a case folder Flow made, so it is the one Flow deletes: a name that
#: names no product, so a rename never strands a folder.
MARKER = ".flow-case"

MESH_END = 0.30
SOLVE_END = 0.95

_RESIDUAL = re.compile(r"Solving for (\w+), Initial residual = ([^,\s]+)")
_TIME = re.compile(r"^Time = (\d+(?:\.\d*)?)\s*$")
_CELLS = re.compile(r"(?:Snapped|Refined) mesh\s*:\s*cells:(\d+)")
_PHASES = [
    # (pattern in the mesher's log, message, fraction at k = 0, step per k, last)
    (re.compile(r"^Feature refinement iteration (\d+)"), "Refining along the part's sharp edges", 0.05, 0.005, 0.10),
    (re.compile(r"^Surface refinement iteration (\d+)"), "Refining near the surface", 0.10, 0.01, 0.13),
    (re.compile(r"^Removing mesh beyond surface intersections"), "Cutting the mesh at the part", 0.13, 0.0, 0.13),
    (re.compile(r"^Shell refinement iteration (\d+)"), "Refining around the part and its wake", 0.14, 0.004, 0.20),
    (re.compile(r"^Splitting mesh at surface intersections"), "Cutting the mesh at the part", 0.20, 0.0, 0.20),
    (re.compile(r"^Morphing phase"), "Fitting the mesh to the surface", 0.21, 0.0, 0.21),
    (re.compile(r"^Morph iteration (\d+)"), "Fitting the mesh to the surface", 0.22, 0.005, 0.27),
    (re.compile(r"^Finished meshing"), "Mesh done", 0.28, 0.0, 0.28),
]


def _num(s: str) -> float:
    try:
        return float(s)
    except ValueError:
        return float("nan")


def _finite(d: Dict[str, float]) -> Dict[str, Optional[float]]:
    """JSON has no NaN: a diverging residual goes out as None."""
    return {k: (v if v == v and abs(v) != float("inf") else None) for k, v in d.items()}


class Run:
    """One study. ``run()`` blocks (run it on a thread); it returns
    ``Results``, raises ``Cancelled`` when ``cancel`` is set (nothing is
    left running) or ``RunFailed`` with a plain-words message and the log.

    Events passed to ``on_event`` (JSON-serialisable dicts):
      {"kind": "stage", "stage": "mesh"|"solve"|"sample", "message", "fraction"}
      {"kind": "mesh", "cells"}
      {"kind": "iteration", "iteration", "fraction",
       "residuals": {Ux, Uy, Uz, p, k, omega}, "coefficients": {Cd, Cl, Cs}}
    Iteration events come at most ten a second (the last one always).

    processors: ranks to run on (default ``case.default_processors``).
    max_iterations: a cap below the mesh level's own (tests use it).
    """

    def __init__(
        self,
        foam: Foam,
        setup: Setup,
        mesh: PartMesh,
        case_dir: str,
        on_event: Callable[[dict], None],
        cancel: threading.Event,
        processors: Optional[int] = None,
        max_iterations: Optional[int] = None,
    ):
        self.foam = foam
        self.setup = setup
        self.mesh = mesh
        self.case_dir = os.path.abspath(case_dir)
        self.on_event = on_event
        self.cancel = cancel
        self.processors = processors
        self.max_iterations = max_iterations
        self.layout: Optional[Layout] = None
        self.cells = 0
        self.timings: Dict[str, float] = {}
        self._fraction = 0.0
        self._last_stage: Optional[dict] = None

    # --- events -----------------------------------------------------------

    def _emit(self, event: dict) -> None:
        if self.cancel.is_set():
            return
        try:
            self.on_event(event)
        except Exception:  # the study goes on even if a listener fails
            pass

    def _stage(self, stage: str, message: str, fraction: float) -> None:
        self._fraction = max(self._fraction, fraction)
        event = {"kind": "stage", "stage": stage, "message": message, "fraction": round(self._fraction, 4)}
        if event == self._last_stage:
            return  # the mesher says some things twice
        self._last_stage = event
        self._emit(event)

    def _log(self, name: str) -> str:
        return os.path.join(self.case_dir, "log." + name)

    # --- running ------------------------------------------------------------

    def _prepare_dir(self) -> None:
        d = self.case_dir
        if not usable_folder(d):  # case_folder finds one that is
            raise RunFailed(
                "OpenFOAM cannot use a folder with a space or a quote in its path: %s" % d
            )
        if os.path.isdir(d) and os.listdir(d):
            if not os.path.exists(os.path.join(d, MARKER)):
                raise RunFailed(("The working folder of this run contains files that are "
                                 "not from Flow, so it was not deleted: %s") % d)
            shutil.rmtree(d)
        os.makedirs(d, exist_ok=True)
        with open(os.path.join(d, MARKER), "w") as f:
            f.write("A %s flow study case; removed when the study runs again.\n" % wire.APP)

    def _program(self, name: str, args: List[str], log: str, parallel: bool = False, on_line=None) -> int:
        lay = self.layout
        assert lay is not None
        env = self.foam.environment()
        argv = [self.foam.which(name)] + args
        if parallel and lay.processors > 1:
            argv = [self.foam.which("mpirun"), "-np", str(lay.processors)] + argv + ["-parallel"]
        return run_program(argv, self.case_dir, env, self._log(log), self.cancel, on_line)

    def run(self) -> Results:
        start = time.monotonic()
        self.setup.check()
        self.mesh.check()
        if self.mesh.triangle_count == 0:
            raise RunFailed("The part does not have a surface to put in the wind tunnel.")
        self._stage("mesh", "Preparing the wind tunnel", 0.0)
        self._prepare_dir()
        lay = layout(self.setup, self.mesh, self.processors)
        if self.max_iterations:
            lv = lay.levels
            lay.levels = type(lv)(
                lv.surface, lv.features, lv.near, lv.wake, int(self.max_iterations), lv.window, lv.processors
            )
        self.layout = lay
        write_case(self.case_dir, self.setup, self.mesh, lay)
        if self.cancel.is_set():
            raise Cancelled()
        self._mesh()
        t = time.monotonic()
        converged = self._solve()
        self.timings["solve"] = time.monotonic() - t
        self._stage("sample", "Reading the results", 0.97)
        labels = self.mesh.bodies or ["Body"]
        bodies = [(i, labels[i] if i < len(labels) else "Body %d" % (i + 1)) for i in lay.bodies]
        results = collect(
            self.case_dir,
            self.setup,
            lay.frame,
            bodies,
            lay.levels.window,
            converged,
            self.cells,
            time.monotonic() - start,
            (lay.domain.lo, lay.domain.hi),
            engine={
                "openfoam": self.foam.version,
                "processors": lay.processors,
                "seconds": {k: round(v, 2) for k, v in self.timings.items()},
            },
            slice_y=lay.slice_y,
            grids=lay.grids,
        )
        if not results.history.get("Cd"):
            raise RunFailed("The flow calculation did not give any forces.", self._log("solve"))
        results.elapsed = time.monotonic() - start
        self._stage("sample", "Done", 1.0)
        return results

    def _mesh(self) -> None:
        lay = self.layout
        assert lay is not None
        t = time.monotonic()
        self._stage("mesh", "Starting the flow engine", 0.01)
        self.foam.environment()  # mounts OpenFOAM's disk image if need be (35 s after boot)
        self._stage("mesh", "Finding the part's sharp edges", 0.02)
        if self._program("surfaceFeatureExtract", [], "features") != 0:
            raise RunFailed(
                ("The surface of the part could not be read. Check that its bodies are "
                 "closed solids."),
                self._log("features"),
            )
        self._stage("mesh", "Building the wind tunnel", 0.03)
        if self._program("blockMesh", [], "background") != 0:
            raise RunFailed("The wind tunnel could not be built.", self._log("background"))
        if lay.processors > 1:
            self._stage("mesh", "Sharing the work across %d cores" % lay.processors, 0.04)
            if self._program("decomposePar", ["-force"], "decompose") != 0:
                raise RunFailed("The mesh could not be divided between the cores.", self._log("decompose"))
        self._stage("mesh", "Meshing around the part", 0.05)
        finished = [False]

        def on_line(line: str) -> None:
            m = _CELLS.search(line)
            if m:
                self.cells = int(m.group(1))
            for pattern, message, f0, step, last in _PHASES:
                m = pattern.match(line)
                if m:
                    k = int(m.group(1)) if m.groups() else 0
                    self._stage("mesh", message, min(f0 + step * k, last))
                    if message == "Mesh done":
                        finished[0] = True
                    break

        status = self._program("snappyHexMesh", ["-overwrite"], "mesh", parallel=True, on_line=on_line)
        if status != 0 or not finished[0]:
            raise RunFailed(
                ("The mesh around the part could not be made. Check that the part does "
                 "not have gaps."),
                self._log("mesh"),
            )
        faces = self._body_faces()
        if faces == 0:
            raise RunFailed(
                "The part is too small or too thin for this mesh setting. Choose a finer mesh.",
                self._log("mesh"),
            )
        self._emit({"kind": "mesh", "cells": self.cells})
        self.timings["mesh"] = time.monotonic() - t
        t = time.monotonic()
        self._stage("mesh", "Starting the flow", 0.29)
        install_fields(self.case_dir, lay.processors)
        if self._program("potentialFoam", ["-writephi"], "initialise", parallel=True) != 0:
            raise RunFailed("The flow around the part could not be started.", self._log("initialise"))
        self.timings["initialise"] = time.monotonic() - t

    def _body_faces(self) -> int:
        """How many faces the bodies' boundaries got, over all ranks."""
        lay = self.layout
        assert lay is not None
        if lay.processors > 1:
            files = [
                os.path.join(self.case_dir, "processor%d" % i, "constant", "polyMesh", "boundary")
                for i in range(lay.processors)
            ]
        else:
            files = [os.path.join(self.case_dir, "constant", "polyMesh", "boundary")]
        total = 0
        names = {"body%d" % b for b in lay.bodies}
        for path in files:
            try:
                with open(path) as f:
                    text = f.read()
            except OSError:
                continue
            for m in re.finditer(r"\n\s*(\w+)\s*\{([^}]*)\}", text):
                if m.group(1) in names:
                    n = re.search(r"nFaces\s+(\d+);", m.group(2))
                    if n:
                        total += int(n.group(1))
        return total

    def _solve(self) -> bool:
        lay = self.layout
        assert lay is not None
        self._stage("solve", "Solving", MESH_END)
        tail = DatTail(os.path.join(self.case_dir, "postProcessing", "coefficients", "0", "coefficient.dat"))
        history: Dict[str, List[float]] = {"Cd": [], "Cl": [], "Cs": []}
        state = {
            "iteration": 0,
            "residuals": {},
            "last_emit": 0.0,
            "stopping": False,
            "converged": False,
            "pending": None,
        }
        max_it = lay.levels.max_iterations
        window = lay.levels.window

        def read_coefficients() -> None:
            rows = tail.read()
            if not rows:
                return
            ic, il, is_ = tail.column("Cd"), tail.column("Cl"), tail.column("Cs")
            if min(ic, il, is_) < 0:
                return
            for r in rows:
                history["Cd"].append(_num(r[ic]))
                history["Cl"].append(_num(r[il]))
                history["Cs"].append(-_num(r[is_]))  # ours is drag x up = -Y

        def flush(force: bool = False) -> None:
            it = state["iteration"]
            if it <= 0:
                return
            read_coefficients()
            if history["Cd"]:
                coeffs = {k: history[k][-1] for k in ("Cd", "Cl", "Cs")}
            else:
                coeffs = {}
            event = {
                "kind": "iteration",
                "iteration": it,
                "fraction": round(MESH_END + (SOLVE_END - MESH_END) * min(it / float(max_it), 1.0), 4),
                "residuals": _finite(state["residuals"]),
                "coefficients": _finite(coeffs),
            }
            now = time.monotonic()
            if force or now - state["last_emit"] >= 0.1:
                self._fraction = max(self._fraction, event["fraction"])
                self._emit(event)
                state["last_emit"] = now
                state["pending"] = None
            else:
                state["pending"] = event
            if not state["stopping"] and settled(history, window):
                state["stopping"] = True
                state["converged"] = True
                set_stop(self.case_dir, lay, "writeNow")
                self._stage("sample", "The forces have settled. Reading the results.", SOLVE_END)

        def on_line(line: str) -> None:
            m = _TIME.match(line)
            if m:
                flush()
                state["iteration"] = int(float(m.group(1)))
                state["residuals"] = {}
                if state["iteration"] >= max_it and not state["stopping"]:
                    state["stopping"] = True
                    self._stage("sample", "Reading the results", SOLVE_END)
                return
            m = _RESIDUAL.search(line)
            if m:
                name = m.group(1)
                if name in ("Ux", "Uy", "Uz", "p", "k", "omega") and name not in state["residuals"]:
                    state["residuals"][name] = _num(m.group(2))

        status = self._program("simpleFoam", [], "solve", parallel=True, on_line=on_line)
        flush(force=True)
        if state["pending"] is not None:
            self._emit(state["pending"])
        if status != 0:
            raise RunFailed(self._solver_failure(), self._log("solve"))
        if not state["stopping"]:
            self._stage("sample", "Reading the results", SOLVE_END)
        return bool(state["converged"])

    def _solver_failure(self) -> str:
        try:
            with open(self._log("solve"), "rb") as f:
                f.seek(0, 2)
                size = f.tell()
                f.seek(max(0, size - 20000))
                tail = f.read().decode("utf-8", "replace")
        except OSError:
            tail = ""
        if "Floating point exception" in tail or re.search(r"\bnan\b", tail, re.I):
            return (
                ("The flow calculation became unstable and was stopped. Try a finer "
                 "mesh, or remove very thin gaps from the part.")
            )
        return "The flow calculation stopped with an error."


def run_study(
    setup: Setup,
    mesh: PartMesh,
    case_dir: str,
    on_event: Callable[[dict], None] = lambda e: None,
    cancel: Optional[threading.Event] = None,
    foam: Optional[Foam] = None,
) -> Results:
    """Convenience: locate OpenFOAM and run one study."""
    foam = foam or Foam.locate()
    if foam is None:
        raise RunFailed(MISSING_MESSAGE)
    return Run(foam, setup, mesh, case_dir, on_event, cancel or threading.Event()).run()
