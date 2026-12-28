### Text of crates/cad-engine/src/surfaceops.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in element_before, passed to refuse
engine-surfaceops-pick-what = Select { $what }
# in element_before, passed to refuse
engine-surfaceops-that-is-not-on-the-part = That geometry no longer exists. Select it again.
# in element_before, passed to refuse
engine-surfaceops-that-is-on-what-it-makes = That was made by this feature. Select something that existed before it.
# in element_before, passed to refuse
engine-surfaceops-that-is-one-it-made-pick = That was made by this feature. Select one that existed before it.
# in feature_of_call, passed to refuse
engine-surfaceops-it-needs-its-id-type-one = Type a value for { $id }
# in feature_of_call, passed to refuse
engine-surfaceops-there-is-no-surface-to-thicken = There is no surface to thicken
# in feature_of_call, passed to refuse
engine-surfaceops-there-are-no-faces-to-offset = There are no faces to offset
# in feature_of_call, passed to refuse
engine-surfaceops-pick-the-faces-to-offset = Select the faces to offset
# in feature_of_call, passed to element_before
engine-surfaceops-faces-to-offset = faces to offset
# in feature_of_call, passed to refuse
engine-surfaceops-there-are-no-faces-to-delete = There are no faces to delete
# in feature_of_call, passed to refuse
engine-surfaceops-pick-the-faces-to-delete = Select the faces to delete
# in feature_of_call, passed to element_before
engine-surfaceops-the-faces-to-delete = the faces to delete
# in feature_of_call, passed to refuse
engine-surfaceops-pick-faces-of-one-body = Select faces of one body
# in feature_of_call, passed to refuse
engine-surfaceops-there-is-no-surface-to-extend = There is no surface to extend
# in feature_of_call, passed to refuse
engine-surfaceops-pick-the-edges-to-extend = Select the edges to extend
# in feature_of_call, passed to element_before
engine-surfaceops-open-edges-to-extend = open edges to extend
# in feature_of_call, passed to refuse
engine-surfaceops-there-is-no-surface-to-repair = There is no surface to repair
# in feature_of_call, passed to refuse
engine-surfaceops-pick-an-edge-of-each-cut = Select an edge of each cut to fill back
# in feature_of_call, passed to element_before
engine-surfaceops-the-edges-of-the-cuts-to = the edges of the cuts to fill back
# in feature_of_call, passed to refuse
engine-surfaceops-there-are-no-faces-to-split = There are no faces to split
# in feature_of_call, passed to refuse
engine-surfaceops-pick-the-sketch-whose-curves-split = Select the sketch whose curves split the faces
# in feature_of_call, passed to refuse
engine-surfaceops-sketch-comes-after-it = { $sketch } comes later in the tree
# in feature_of_call, passed to refuse
engine-surfaceops-pick-the-faces-to-split = Select the faces to split
# in feature_of_call, passed to element_before
engine-surfaceops-the-faces-to-split = the faces to split
# in cut_from, passed to refuse
engine-surfaceops-there-are-no-bodies-to-cut = There are no bodies to cut
engine-surfaceops-cut-by-a-sketch-a-plane = Cut by a sketch, a plane, a face, a surface or a curve
# in cut_tool, passed to element_before
engine-surfaceops-a-sketch-a-plane-a-face = a sketch, a plane, a face, a surface or a curve
# in said, passed to map_or_else
engine-surfaceops-a-feature = A feature
# in said, passed to map_or_else
engine-surfaceops-a-body = a body
# in folded: under a surface in Thicken's box, which builds all the same; $radius and $thickness in mm, $thickness on one side
engine-surfaceops-it-folds-over-itself-where-it = The result folds over itself where the surface has a radius of { $radius } mm. The thickness on that side ({ $thickness } mm) must be less than the radius.
