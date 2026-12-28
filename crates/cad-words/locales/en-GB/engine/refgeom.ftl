### Text of crates/cad-engine/src/refgeom.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in datum_of, passed to refuse
engine-refgeom-value-is-not-a-number = { $value } is not a number
# in datum_of, passed to refuse
engine-refgeom-it-cannot-be-placed-by-those = Those references do not define a position
# in sketch_plane, passed to refuse
engine-refgeom-label-is-not-a-plane = { $label } is not a plane
# in sketch_plane, passed to refuse
engine-refgeom-that-is-made-after-label-of = That comes after { $name } in the tree. Select an earlier plane or face.
# in sketch_plane, passed to refuse
engine-refgeom-label-did-not-build-fix-it = { $label } could not be built. Fix it or select another plane.
# in ref_from, passed to refuse
engine-refgeom-a-reference-it-is-placed-by = A reference it uses is no longer in the part
# in ref_from, passed to refuse
engine-refgeom-label-is-made-after-it-so = { $label } comes later in the tree, so it cannot be used as a reference
# in ref_from, passed to refuse
engine-refgeom-label-is-a-curve-pick-its = { $label } is a curve. Select its edge, { $label }:Edge1.
# in ref_from, passed to refuse
engine-refgeom-label-is-not-a-plane-an = { $label } is not a plane, an axis or a point
# in ref_from, passed to refuse
engine-refgeom-that-is-no-longer-in-label = That geometry is no longer in { $label }. Select it again.
# in ref_from, passed to refuse
engine-refgeom-pick-a-curve-or-a-point = Select a curve or a point of the sketch
# in ref_from, passed to refuse
engine-refgeom-pick-a-curves-edge = Select a curve's edge
# in ref_from, passed to refuse
engine-refgeom-that-cannot-place-it-pick-a = That cannot be used as a reference. Select a plane, a face, an edge or a vertex.
# in ref_from, passed to refuse
engine-refgeom-that-word-is-not-on-the = That { $word } no longer exists on the part. Select it again.
# in ref_from, passed to refuse
engine-refgeom-that-word-is-made-by-a = That { $word } is made by a later feature, so it cannot be used as a reference
# in ref_from, passed to refuse
engine-refgeom-that-word-was-split-by-a = That { $word } was split by a later feature. Select one of its pieces.
# in ref_from: the kind of element a sentence names ("That { $kind } is …")
engine-refgeom-face = face
# in ref_from
engine-refgeom-edge = edge
# in ref_from
engine-refgeom-vertex = vertex
