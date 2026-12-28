"""A report: one finished run of an analysis, a node under it in the tree.

What it keeps in the part's file is small: when it ran, its name if the
user gave it one, how its plots show (``plots``: each plot's settings, ``plots.py``), and a summary of the run (``summary``: the coefficients,
forces, the run's numbers, the settled histories thinned, a fingerprint of
the part it ran on). The run's fields (the pressure on the part, the
slices, the flow kept for streamlines) stay in the extension's data
folder, ``<data>/<folder>``, loaded when the report is first shown. A part
opened where they are gone still shows the summary.

Standard library only; Python 3.9+.
"""

from __future__ import annotations

import os
import sys
from typing import Any, Dict, Optional

import flow
from flow import store

from common import DATA, new_id, when_short


class Report:
    def __init__(self, id: str, when: Optional[str], folder: str, summary: dict,
                 name: Optional[str] = None):
        self.id = id
        self.when = when  # "2026-10-16 09:55" (``common.stamp``)
        self.folder = folder  # under DATA: "reports/<id>", or a v1 study's "studies/<id>"
        self.summary = summary or {}
        self.name = name  # typed by the user; None: "Report · <when>"
        # each plot's settings, by its key (``plots.settings``)
        self.plots: Dict[str, dict] = {}
        self._results: Optional[flow.Results] = None
        self._loaded = False
        self._mesh: Optional[flow.PartMesh] = None
        self._mesh_loaded = False

    @staticmethod
    def new(when: str, summary: dict) -> "Report":
        rid = new_id("r")
        return Report(rid, when, os.path.join("reports", rid), summary)

    @staticmethod
    def from_state(d: dict) -> "Report":
        r = Report(d.get("id") or new_id("r"), d.get("when"), d.get("folder") or "",
                   d.get("summary") or {}, d.get("name"))
        r.plots = {k: dict(v) for k, v in (d.get("plots") or {}).items() if isinstance(v, dict)}
        return r

    def state(self) -> dict:
        return {"id": self.id, "when": self.when, "folder": self.folder,
                "summary": self.summary, "name": self.name, "plots": self.plots}

    def path(self) -> str:
        return os.path.join(DATA, self.folder)

    @property
    def results(self) -> Optional[flow.Results]:
        """The run's fields, if this computer has them (loaded once)."""
        if not self._loaded:
            self._loaded = True
            folder = self.path()
            if self.folder and os.path.isdir(folder):
                try:
                    self._results = store.load(folder)
                except Exception as e:  # a damaged folder: the summary stays
                    print("flow: could not load %s: %s" % (folder, e), file=sys.stderr)
        return self._results

    def keep(self, results: Any) -> None:
        """A run's results, just saved to its folder."""
        self._results = results
        self._loaded = True

    @property
    def mesh(self) -> Optional[flow.PartMesh]:
        """The part the run ran on, if this computer has it (loaded
        once); None for a run from before runs kept it."""
        if not self._mesh_loaded:
            self._mesh_loaded = True
            folder = self.path()
            if self.folder and os.path.isdir(folder):
                try:
                    self._mesh = store.load_mesh(folder)
                except Exception as e:  # a damaged folder: drawn as before
                    print("flow: could not load the part in %s: %s" % (folder, e), file=sys.stderr)
        return self._mesh

    def keep_mesh(self, mesh: Any) -> None:
        """The part a run ran on, just saved to its folder."""
        self._mesh = mesh
        self._mesh_loaded = True

    def label(self) -> str:
        return self.name or "Report · %s" % when_short(self.when)
