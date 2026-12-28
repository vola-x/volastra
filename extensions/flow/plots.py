"""A report's plots, one at a time: the ways
of showing a report's results in the view, as rows of kind ``plot``
under the report.

Selecting a plot shows it in the view, its settings floating at the
view's bottom left (the tool pane); selecting anything else hides it; a
report's row selected shows its first plot. What layers on a plot is a
switch in its tool pane (the Flow plot's Pressure, Streamlines, Slice
and Tunnel; Speed Range's CG and neutral point, and Elevons). The report
stays in the right pane, scrolled to the plot's section.

A plot's id is its report's and its key: ``r1a2b/speed_range``. Its
settings are kept per report, in the report's state (``Report.plots``),
starting from ``DEFAULTS`` (and, for a report saved before plots, from
what the tab's bar toggles were).

Standard library only; Python 3.9+.
"""

from __future__ import annotations

import copy
from typing import Any, Dict, List, Optional, Tuple

KIND = "plot"
SEP = "/"

# (key, label, icon), in the tree's order: the first is what a report's
# row shows
TUNNEL = [("flow", "Flow", "flow-plot"), ("forces", "Forces", "forces"), ("by_body", "Drag by Body", "by-body")]
SWEEP = [("flow", "Flow", "flow-plot"), ("balance", "Balance", "balance")]
FLIGHT = [("balance", "Balance", "balance"), ("span", "Lift Along the Span", "span"), ("trim", "Trim", "trim"),
          ("speed_range", "Speed Range", "speed"), ("disturb", "Disturb", "disturbance"),
          ("flight_modes", "Flight Modes", "modes"), ("geometry", "Wing Geometry", "wing-geometry")]
LABELS = {k: label for k, label, _ in TUNNEL + SWEEP + FLIGHT}

# each plot's settings as a report starts with them
DEFAULTS: Dict[str, dict] = {
    # what layers on the flow: the pressure on the part (its colours'
    # range, None: ``common.CP_RANGE``), the streamlines, a slice of the
    # air's speed (which), the wind tunnel's box
    "flow": {"pressure": True, "streamlines": False, "slice": False, "tunnel": False,
             "cp_min": None, "cp_max": None, "slice_index": 5},
    # the CG and neutral point on the part, the elevons drawn in the accent
    "speed_range": {"markers": True, "surfaces": True},
    # the mode the plot flies (None: the report's first that plays)
    "flight_modes": {"mode": None},
    # what hits it (``flight_motion.WHATS``), how hard, how long, the
    # stick's axis, the simulation flown beside it
    "disturb": {"what": "side_gust", "strength": None, "lasting": None, "axis": "pitch", "compare": None},
}


def plot_id(report_id: str, key: str) -> str:
    return "%s%s%s" % (report_id, SEP, key)


def split(node: Optional[str]) -> Tuple[Optional[str], Optional[str]]:
    """A plot's id as its report's id and its key; (node, None) for
    anything else."""
    if not node or SEP not in node:
        return node, None
    rid, key = node.rsplit(SEP, 1)
    return rid, key


def settings(r: Any, key: str) -> dict:
    """The report's settings of one of its plots (made from the defaults
    the first time: kept in ``r.plots``, saved with the report)."""
    plots = getattr(r, "plots", None)
    if plots is None:
        plots = r.plots = {}
    s = plots.get(key)
    if not isinstance(s, dict):
        s = plots[key] = copy.deepcopy(DEFAULTS.get(key, {}))
    for k, v in DEFAULTS.get(key, {}).items():
        s.setdefault(k, copy.deepcopy(v))
    return s


def from_bar(shown: Dict[str, Any]) -> Dict[str, dict]:
    """A report's plot settings from a tab saved before plots: its bar's
    toggles (``show``) and the slice it stepped to (``slice``)."""
    flow = copy.deepcopy(DEFAULTS["flow"])
    for k in ("pressure", "streamlines", "slice", "tunnel"):
        if k in shown:
            flow[k] = bool(shown[k])
    if "slice_index" in shown:
        flow["slice_index"] = int(shown["slice_index"])
    return {"flow": flow}


def node(report_id: str, key: str, label: str, icon: str) -> dict:
    return {"id": plot_id(report_id, key), "kind": KIND, "label": label, "icon": icon}


def nodes(report_id: str, defs: List[Tuple[str, str, str]]) -> List[dict]:
    return [node(report_id, k, label, icon) for k, label, icon in defs]


def subtitle(r: Any, analysis: Any) -> str:
    """Under a plot's title in its tool pane: its report and analysis
    ("Report · 14:02 · Flight Analysis")."""
    return "%s · %s" % (r.label(), analysis.name)


def section(sec: dict, report_id: str, key: str, shown_key: Optional[str], shown: bool = True) -> dict:
    """A report's section linked to its plot: the pane scrolls to it when
    the plot is selected; "In the view" while the plot shows it."""
    out = dict(sec)
    out["plot"] = plot_id(report_id, key)
    out["shown"] = bool(shown and shown_key == key)
    return out


__all__ = ["KIND", "TUNNEL", "SWEEP", "FLIGHT", "DEFAULTS", "plot_id", "split", "settings", "nodes",
           "section", "subtitle", "from_bar"]
