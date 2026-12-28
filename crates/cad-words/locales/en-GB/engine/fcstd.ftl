### Text of crates/cad-engine/src/fcstd: FreeCAD's files opened as parts and assemblies.
### Each reason says why one feature of the file is not editable here, after a colon
### ("Import1: …") or "because".

# a step of a kind no tool here makes
engine-fcstd-no-tool = this type of feature is not supported
# a step set in a way its tool here has nothing for
engine-fcstd-no-setting = it uses a setting that is not supported
# a step on a face, an edge or a step that is not there, or could be several
engine-fcstd-not-found = a face, edge or sketch it uses could not be found
# a step made with its tool, its result another shape than the file's
engine-fcstd-came-out-different = the rebuilt feature did not match the original
# a step its tool refused
engine-fcstd-did-not-build = the feature could not be rebuilt
# a step the file has no result of: it had failed there
engine-fcstd-no-shape = the file contains no geometry for it
# a step that leaves the body as it was: a cut that misses it
engine-fcstd-no-change = it has no effect on the part
# the opening stopped part way
engine-fcstd-stopped = opening was cancelled
# a shape an add-on's script made there, which is not run
engine-fcstd-made-by-an-add-on = it was made with an add-on, which is not supported
# a shape the file keeps with no steps either
engine-fcstd-no-steps = the file contains only its geometry
# the file is no document of FreeCAD's, or is damaged
engine-fcstd-not-read = it is damaged, or not a FreeCAD file
# a file with nothing a part is made of: drawings, tables, meshes
engine-fcstd-holds-no-part = it contains no bodies, shapes or sketches
# a file of so many components that it is no real assembly
engine-fcstd-too-many-components = it has too many components
# why something in an assembly is not in the assembly here, after its name and a colon
engine-fcstd-is-a-mesh = it is a mesh, which cannot be used as a part
engine-fcstd-is-scaled = it is a scaled copy of a part, which is not supported
engine-fcstd-geometry-not-in-file = the file does not contain its geometry
engine-fcstd-links-to-nothing = the part it links to could not be found
engine-fcstd-is-inside-itself = it contains itself
# why a joint has no mates here, after its name and a colon
engine-fcstd-joint-type = this type of joint is not supported
engine-fcstd-joint-limits = its limits are not supported
engine-fcstd-joint-off = it is suppressed
engine-fcstd-joint-lost = a face, edge or part it uses could not be found
engine-fcstd-joint-apart = the parts are not positioned as it requires
engine-fcstd-joint-nothing = no mate gives the same movement
engine-fcstd-joint-against = it conflicts with other joints
engine-fcstd-joint-drawn = it is attached to a sketch in the assembly
# why a part of an assembly is its geometry alone, after its name and a colon
engine-fcstd-file-not-found = the original file was not found
engine-fcstd-file-has-changed = the original file has changed since it was added to the assembly
