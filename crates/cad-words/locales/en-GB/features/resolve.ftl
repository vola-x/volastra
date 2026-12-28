### Text of crates/cad-features/src/resolve.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in element, passed to unwrap_or_else
features-resolve-what-is-gone-pick-it-again = { $what } no longer exists. Select it again.
# in kind_word, passed to k
features-resolve-that-face = That face
# in kind_word, passed to k
features-resolve-that-edge = That edge
# in kind_word, passed to k
features-resolve-that-vertex = That vertex
# in datum_of, passed to refuse
features-resolve-that-reference-did-not-build-or = That reference failed or no longer exists. Fix it or select another.
# in curve_of, passed to refuse
features-resolve-that-sketch-is-gone-pick-it = That sketch no longer exists. Select another.
# in curve_of, passed to refuse
features-resolve-that-curve-is-no-longer-in = That curve is no longer in its sketch. Select it again.
features-resolve-that-edge-is-not-straight-or = That edge is not straight or round. Select a line, a circle or an axis.
# in element_line
features-resolve-that-face-has-no-axis-pick = That face has no axis. Select a straight edge, a cylinder or a plane.
# in element_line, passed to Err
features-resolve-that-is-a-point-pick-a = That is a point. Select a straight edge, a cylinder or a plane.
# in curve_line, passed to Err
features-resolve-that-curve-is-not-straight-or = That curve is not straight or round. Select a line or a circle.
features-resolve-that-is-a-point-pick-a-2 = That is a point. Select a straight edge, an axis or a plane.
# in axis_of, passed to refuse
features-resolve-that-plane-has-no-normal = That plane does not have a usable direction
# in axis_of, passed to refuse
features-resolve-that-joined-curve-is-not-one = That joined curve is not one straight line. Select a line or an axis.
# in axis_of, passed to refuse
features-resolve-that-curve-did-not-build-or = That curve failed or no longer exists. Select another.
# in axis_of, passed to refuse
features-resolve-that-edge-is-no-longer-on = That edge is no longer on its curve. Select it again.
# in axis_of, passed to refuse
features-resolve-that-is-not-an-axis-or = That is not an axis or a plane. Select an edge, a face or an axis.
# in axis_of, passed to refuse
features-resolve-that-line-has-no-length-pick = That line has no length. Select another.
features-resolve-that-is-not-a-place-one = That position is not valid. Check the variables it uses.
# in plane_of, passed to datum_of
features-resolve-that-is-not-a-plane-pick = That is not a plane. Select a plane or a flat face.
# in plane_of, passed to refuse
features-resolve-that-face-is-not-flat-pick = That face is not flat. Select a plane or a flat face.
# in neutral_of, passed to refusal
features-resolve-that-face-cannot-be-used = That face cannot be used
# in neutral_of, passed to refuse
features-resolve-that-face-has-no-normal = That face does not have a usable direction at that point
# in flat_face, passed to element
features-resolve-the-face-the-holes-go-on = The face for the holes
# in flat_face, passed to refuse
features-resolve-holes-go-on-a-flat-face = Select a flat face for the holes
# in flat_face, passed to refuse
features-resolve-pick-the-face-the-holes-go = Select the face for the holes
# in on_curve, passed to refuse
features-resolve-that-curve-has-no-ends-to = That curve does not have ends to select
# in on_curve, passed to refuse
features-resolve-that-curve-has-no-centre-pick = That curve has no centre. Select one of its ends.
# in point_at, passed to datum_of
features-resolve-that-is-not-a-point-pick = That is not a point. Select a vertex or a sketch's point.
# in profile_of, passed to refuse
features-resolve-that-sketch-has-nothing-to-sweep = That sketch has nothing to sweep. Draw a closed shape in it.
# in profile_of, passed to refuse
features-resolve-that-is-no-profile-pick-a = That cannot be a profile. Select a sketch, a sketch region or a flat face.
# in profile_shape, passed to refusal
features-resolve-a-region-picked-is-no-longer = A selected region is no longer closed. Select the regions again.
# in profile_shape, passed to refuse
features-resolve-that-is-a-curve-not-a = That is a curve, not a profile. Select a sketch, a sketch region or a flat face.
# in profile_shape, passed to refuse
features-resolve-curves-are-read-with-their-chains = These curves cannot be used here
# in profile_shape, passed to refuse
features-resolve-there-are-no-curves = There are no curves to use
# in profile_shape, passed to refuse
features-resolve-that-face-is-not-flat-pick-2 = That face is not flat. Select a flat face or a sketch.
# in surface_profile_shape, passed to refuse
# in surface_profile_shape, passed to refuse
features-resolve-that-is-a-curve-not-a-2 = That is a curve, not a profile. Select a sketch or a face.
# in surface_profile_shape, passed to refuse
features-resolve-that-is-no-profile-pick-a-2 = That cannot be a profile. Select a sketch or a face.
# in path_of, passed to refusal
features-resolve-that-curve-cannot-be-used = That curve cannot be used
# in path_of, passed to refuse
features-resolve-that-edge-cannot-be-used = That edge cannot be used
# in path_of, passed to refuse
features-resolve-a-construction-curve-is-for-reference = That is a construction curve. Select a normal curve.
# in path_of, passed to refuse
features-resolve-that-is-a-point-not-a = That is a point, not a curve. Select a curve.
# in path_of, passed to refuse
features-resolve-that-is-no-path-pick-edges = That cannot be a path. Select edges or sketch curves.
# in bodies_of, passed to refuse
features-resolve-that-is-not-a-body-pick = That is not a body. Select a body or a face of one.
# in bodies_of, passed to refuse
features-resolve-that-is-every-body-a-pattern = That selects every body in the pattern. Select one of them.
# in bodies_of, passed to refuse
features-resolve-that-body-is-not-here-before = That body does not exist before this feature. Select an earlier one.
# in bodies_each, passed to refuse
features-resolve-that-pattern-made-no-bodies-before = That pattern does not have any bodies to use here. It copies features, or comes later in the tree.
# in cutter_of, passed to refuse
features-resolve-that-cannot-cut-or-end-anything = That cannot be used here. Select a face, a plane, a surface or a sketch.
# in edges_of, passed to elements_of
# in faces_of_body, passed to elements_of
# in elements_of, passed to Some
features-resolve-its-edges-are-all-on-one = Select edges on one body only
# in elements_of
features-resolve-its-faces-are-all-on-one = Select faces on one body only
# in refusals, passed to new
features-resolve-cannot-use-a-pick = invalid selection
