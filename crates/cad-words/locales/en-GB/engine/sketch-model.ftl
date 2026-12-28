### Text of crates/cad-engine/src/sketch_model.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in target_named, passed to refuse
engine-sketch-model-pick-a-face-an-edge-or = Select a face, an edge or a vertex of the model
# in target_named, passed to refuse
engine-sketch-model-that-kind-is-not-on-the = That { $kind } no longer exists on the part. Select it again.
# in found_before, passed to map_or_else
engine-sketch-model-this-sketch = this sketch
# in found_before, passed to refuse
engine-sketch-model-that-kind-is-made-by-a = That { $kind } is made by a feature after { $label }, so the sketch cannot use it
# in found_before, passed to refuse
engine-sketch-model-that-kind-was-split-by-a = That { $kind } was split by a feature after { $sketch }. Select one of its pieces.
# in support, passed to refuse
engine-sketch-model-a-sketch-goes-on-a-plane = Select a plane or a flat face for the sketch
# in support, passed to refuse
engine-sketch-model-that-is-made-after-label-of = That comes after { $name } in the tree. Select an earlier plane or face.
# in support, passed to refuse
engine-sketch-model-that-face-is-not-on-the = That face no longer exists on the part
# in sources_of, passed to refuse
engine-sketch-model-a-sketch-cannot-refer-to-itself = A sketch cannot refer to itself
# in sources_of, passed to refuse
engine-sketch-model-other-is-made-after-this-sketch = { $other } comes after this sketch in the tree, so the sketch cannot use it
# in sources_of, passed to refuse
engine-sketch-model-that-is-not-on-the-part = That geometry no longer exists on the part
# in link, passed to refuse
engine-sketch-model-that-what-gives-nothing-in-the = That { $what } does not add any curves to the sketch
# in link, passed to refuse
engine-sketch-model-that-what-does-not-cross-the = That { $what } does not cross the sketch plane
# in link, passed to refuse: a plane selected into a sketch whose plane it is parallel to
engine-sketch-model-that-plane-is-parallel-to = That plane is parallel to the sketch, so it does not cross it
# in pending, passed to refuse
engine-sketch-model-pending-external-j-does-not-exist = the new external reference { $j } does not exist in this change
# in apply_ops, passed to NotBuilt
engine-sketch-model-that-change-to-a-sketch-is = That change to a sketch is not supported yet
# in apply_ops, passed to refuse
engine-sketch-model-that-element-gives-nothing-in-the = That { $element } does not add any curves to the sketch
# in apply_ops, passed to refuse
engine-sketch-model-external-geo-does-not-exist = the external reference { $geo } does not exist
# in apply_ops, passed to refuse
engine-sketch-model-that-external-is-linked-to-nothing = That reference is not linked to the model
# in copy_held_by, passed to refuse
engine-sketch-model-that-external-is-not-there = That reference does not exist
# in intersect, passed to refuse
engine-sketch-model-intersection-curve-takes-faces-bodies-and = Select faces, bodies or surfaces for Intersection Curve
# in intersect, passed to refuse
engine-sketch-model-object-is-made-after-this-sketch = { $object } comes after this sketch in the tree, so the sketch cannot use it
# in intersect, passed to PART
engine-sketch-model-nothing-of-the-part-crosses-the = The part does not cross the sketch plane
# in intersect, passed to else
engine-sketch-model-object-does-not-cross-the-sketch = { $object } does not cross the sketch plane
# in pierce, passed to refuse
engine-sketch-model-pending-geometry-index-does-not-exist = pending geometry { $index } does not exist in this batch
# in pierce, passed to refuse
engine-sketch-model-pierce-takes-an-edge-or-a = Select an edge or a curve for Pierce
# in pierce, passed to refuse
engine-sketch-model-that-element-lies-in-the-sketch = That { $element } is in the sketch plane, so it does not pierce it
# in pierce, passed to refuse
engine-sketch-model-pick-a-point-of-the-sketch = Select a point of the sketch to pierce
# in pierce, passed to refuse
engine-sketch-model-pierce-made-no-relation = The Pierce relation could not be added
# in set_support, passed to refuse
engine-sketch-model-sketch-is-not-a-sketch = { $sketch } is not a sketch
# in set_support, passed to refuse
engine-sketch-model-that-sketch-is-gone = That sketch no longer exists
# in word: the kind of element a sentence names ("That { $kind } is …")
engine-sketch-model-face = face
# in word
engine-sketch-model-edge = edge
# in word
engine-sketch-model-vertex = vertex
# in sketch_source, passed to refuse
engine-sketch-model-that-is-no-longer-in-its = That entity is no longer in its sketch. Select it again.
# in sketch_source, passed to refuse
engine-sketch-model-pick-a-curve-or-a-point = Select a curve or a point of that sketch
