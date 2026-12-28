### Text of crates/cad-occt/cpp/fills.cpp, moved unchanged:
### the bridge throws a failure in the user's words by its id (said.h),
### which cad_occt::surfaces::said reads. Each message's comment names the
### C++ function it is in.

# in lineOn, velar_face_made
occt-fills-the-fill-makes-no-face-within = The fill could not make a surface inside these edges

# in skin_faces_made
occt-fills-the-surface-makes-no-face-between = No surface could be made between these curves

# in sections_made
occt-fills-through-one-direction-takes-two-or = Through one direction needs two or more curves

# in geomfill_made
occt-fills-curves-are-disjoint = The curves do not touch.

# in filling_made
occt-fills-boundary-edges-must-be-added-in = Boundary edges must be added in a consecutive order

# in halves_made
occt-fills-the-closed-edge-it-fills-is = The closed edge it fills no longer exists

# in projected_made
occt-fills-the-two-sketches-are-on-parallel = The two sketches are on parallel planes, so their curves never cross

# in projected_made
occt-fills-the-sketches-curves-do-not-cross = The two sketches' curves do not cross when projected

# in edge_facts, edge_part_made, edge_samples, edge_tip, edges_nearest, skin_faces_made, velar_face_made, velar_sides
occt-fills-that-is-no-edge = That is not an edge

# in velar_face_made
occt-fills-velarium-gave-no-surface = The surface could not be created

# in edge_tip
occt-fills-that-curve-has-no-way-there = The curve does not have a direction at that end

# in face_frame, face_nearest_frame
occt-fills-that-is-no-face = That is not a face

# in edge_nurbs
occt-fills-that-edge-is-not-on-it = That edge is not on the surface

# in edge_nurbs
occt-fills-that-edge-has-no-curve = That edge does not have a curve

# in bezier_edge_made
occt-fills-a-curve-takes-two-points-or = A curve needs two points or more

# in bezier_edge_made
occt-fills-the-curve-does-not-build = The curve could not be built

# in edges_nearest
occt-fills-those-curves-cannot-be-measured = Those curves cannot be measured

# in edge_part_made
occt-fills-that-curve-cannot-be-cut-there = That curve cannot be cut there

# in closed_solids_made, no edge left open
occt-fills-these-surfaces-do-not-close-a = These surfaces do not enclose a volume. Close the gap, or set Result to Surface.

# in closed_solids_made: how many edges are left open and near where the first is, in mm to a tenth
occt-fills-these-surfaces-do-not-close-open = These surfaces do not enclose a volume. { $open ->
    [one] { $open } edge is
   *[other] { $open } edges are
} open, the first near ({ $x }, { $y }, { $z }) mm. Close the gap, or set Result to Surface.
