### Text of crates/cad-sketch/src/ops.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in whole_only, passed to invalid
sketch-ops-name-changes-only-as-a-whole = { $name } can only be changed as a whole. Use Explode Entities to change its curves one by one.
# in apply_one, passed to invalid
sketch-ops-geometry-geo-does-not-exist = geometry { $geo } does not exist
# in apply_one, passed to invalid
sketch-ops-pending-geometry-index-does-not-exist = pending geometry { $index } does not exist in this batch
# in apply_one, passed to invalid
sketch-ops-constraint-id-does-not-exist = constraint { $id } does not exist
# in apply_one, passed to invalid
sketch-ops-that-sketch-is-on-a-plane = that sketch is on a plane
# in apply_one, passed to invalid
sketch-ops-only-the-sketchs-geometry-can-be = only the sketch's geometry can be moved
# in apply_one, passed to invalid
sketch-ops-the-axes-and-externals-cannot-be = the axes and linked geometry cannot be deleted
# in apply_one, passed to invalid
sketch-ops-only-a-3d-sketchs-curves-join = only a 3D sketch's curves can be joined
# in apply_one, passed to invalid
sketch-ops-only-the-sketchs-curves-join = only the sketch's curves can be joined
# in apply_one, passed to invalid
sketch-ops-a-3d-sketch-has-no-entities = This 3D sketch is empty.
# in apply_one, passed to invalid
sketch-ops-name-came-with-no-copy-of = { $name } came with no copy of its template
# in apply_one, passed to invalid
sketch-ops-an-entitys-scale-is-more-than = an entity's scale is more than 0
# in apply_one, passed to invalid
sketch-ops-entity-id-does-not-exist = entity { $id } does not exist
# in apply_one, passed to invalid
sketch-ops-only-a-3d-sketchs-curves-are = only a 3D sketch's curves are drawn in space
# in apply_one, passed to invalid
sketch-ops-only-the-sketchs-geometry-can-change = only the sketch's geometry can change to construction
# in apply_one, passed to invalid
sketch-ops-constraint-constraint-is-not-a-dimension = constraint { $constraint } is not a dimension
# in apply_one, passed to invalid
sketch-ops-the-copy-is-no-mirror-of = the copy does not mirror that curve
# in show_control_points, passed to invalid
sketch-ops-not-a-b-spline = not a B-spline
# in ctx_links, passed to NotBuilt
sketch-ops-a-pending-external-needs-the-model = A new external reference needs a link to the model
# in set_end, passed to invalid
sketch-ops-that-curve-has-no-end-to = That curve does not have an end to move
# in trim, passed to invalid
sketch-ops-that-curve-does-not-trim = That curve cannot be trimmed
# in trim, passed to invalid
sketch-ops-only-a-circle-or-an-ellipse = only a circle or an ellipse can be opened
# in split, passed to invalid
sketch-ops-split-entities-takes-a-curve-away = Click a curve, away from its ends
# in extend, passed to invalid
sketch-ops-no-such-curve = the curve does not exist
# in extend, passed to invalid
sketch-ops-that-curve-has-no-end-to-2 = That curve does not have an end to extend
# in fillet, passed to invalid
sketch-ops-a-fillet-takes-the-corner-where = Select a corner where two curves meet
# in fillet, passed to invalid
sketch-ops-that-corner-does-not-take-it = Unable to round that corner. The radius is too large, or the curves are tangent.
# in set_geometry, passed to invalid
sketch-ops-a-curve-keeps-its-kind = A curve's kind cannot be changed
