"""Flow studies: a virtual wind tunnel for a CAD part, on OpenFOAM.

The engine of the "Flow studies" extension. The extension's stdio layer
(``extensions/flow/main.py``) drives it; nothing here talks to the app.

    foam = Foam.locate()            # None: show MISSING_MESSAGE
    case_dir = case_folder(folder + "/case", study_id)  # where OpenFOAM can work
    run = Run(foam, setup, part_mesh, case_dir, on_event, cancel)
    results = run.run()             # blocks; Cancelled / RunFailed
    store.save(results, folder)     # compact, reloadable
    cp = map_to_vertices(results.surface, part_mesh)

Modules: ``foam`` (finding and running OpenFOAM, cancel), ``geometry``
(the part, frames, frontal area), ``case`` (the wind tunnel case),
``convergence`` (when to stop), ``run`` (the stages and progress),
``results`` (reading outputs, mapping onto the part), ``field`` (the flow
kept round the part, streamlines traced in it), ``seeds`` (where
streamlines start), ``store`` (saving results), ``recording`` (recording
and replaying runs).

Python 3.9+, standard library only: the app may run it with
/usr/bin/python3.
"""

from __future__ import annotations

from .case import FLUIDS, MESH_LEVELS, Setup
from .foam import INSTALL_STEPS, MISSING_MESSAGE, Cancelled, Foam, RunFailed, case_folder
from .geometry import DIRECTIONS, Frame, PartMesh, box_mesh, frontal_area, length_along
from .results import Results, Slice, Streamline, Surface, map_to_vertices
from .run import Run
from . import recording, store

__all__ = [
    "Cancelled",
    "DIRECTIONS",
    "FLUIDS",
    "Foam",
    "Frame",
    "INSTALL_STEPS",
    "MESH_LEVELS",
    "MISSING_MESSAGE",
    "PartMesh",
    "Results",
    "Run",
    "RunFailed",
    "Setup",
    "Slice",
    "Streamline",
    "Surface",
    "box_mesh",
    "case_folder",
    "frontal_area",
    "length_along",
    "map_to_vertices",
    "recording",
    "store",
]
