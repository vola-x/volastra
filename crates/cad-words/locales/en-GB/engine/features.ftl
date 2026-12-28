### Text of crates/cad-engine/src/features.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in bodies_of, passed to refuse
engine-features-the-part-has-nothing-built-yet = The part has nothing built yet
# in of_bodies, passed to refuse
engine-features-id-is-a-curve-this-takes = { $id } is a curve. Select an edge or a face of a body.
# in edge_ref, passed to refuse
engine-features-a-fillet-rounds-edges-pick-an = Select an edge or a face to fillet
# in edge_ref, passed to refuse
engine-features-kind-is-not-on-the-body = { $kind } no longer exists on the body. Select it again.
# in what_word, passed to k
engine-features-that-face = That face
# in what_word, passed to k
engine-features-that-vertex = That vertex
# in what_word, passed to k
engine-features-that-edge = That edge
# in target_of, passed to refuse
engine-features-pick-what = Select { $what }
# in target_of, passed to refuse
engine-features-that-is-not-on-the-part = That geometry no longer exists. Select it again.
# in face_ref, passed to refuse
engine-features-pick-the-faces-what-faces-of = Select the faces { $what }. They must all be on one body.
# in face_ref, passed to refuse
engine-features-that-face-is-not-on-the = That face no longer exists on the body. Select it again.
# in face_ref, passed to refuse
engine-features-that-face-is-one-it-made = That face was made by this feature. Select a face that existed before it.
# in faces_picked, passed to refuse
engine-features-pick-the-faces-what = Select the faces { $what }
# in faces_picked, passed to refuse
engine-features-pick-faces-of-one-body = Select faces of one body
# in body_named, passed to refuse
engine-features-name-is-not-a-body-here = { $name } does not exist at this point in the tree. Select an earlier body.
# in body_named, passed to refuse
engine-features-name-made-more-than-one-body = { $name } made more than one body. Select one of them.
# in sketch_of, passed to refuse
engine-features-name-is-not-a-sketch = { $name } is not a sketch
# in pick_of, passed to refuse
engine-features-label-is-made-after-it-so = { $label } comes later in the tree, so it cannot be used here
# in pick_of, passed to refuse
engine-features-that-is-no-longer-in-the = That entity is no longer in the sketch. Select it again.
# in pick_of, passed to refuse
engine-features-pick-a-curve-or-a-point = Select a curve or a point of the sketch
# in pick_of, passed to refuse
engine-features-pick-a-face-an-edge-or = Select a face, an edge or a vertex
# in pick_of, passed to target_of
engine-features-a-face-an-edge-or-a = a face, an edge or a vertex
# in profile_from, passed to target_of
engine-features-a-sketch-or-a-flat-face = a sketch or a flat face
# in guide_pick, passed to refuse
engine-features-a-guide-or-a-path-is = Select a sketch, a sketch curve or an edge for a guide or path
# in feature_of_call, passed to refuse
engine-features-tool-is-not-built-from-a = { $tool } is not built from a call yet
# in sentence_of
engine-features-a-face-it-was-given-is = A selected face no longer exists.
# in sentence_of
engine-features-its-edge = its edge
# in sentence_of, passed to total
engine-features-all-total-of-its-edges = all { $total } of its edges
# in sentence_of, passed to else
engine-features-lost-of-its-total-edges = { $lost } of its { $total } edges
# in sentence_of, passed to Text
engine-features-it-lost-what-when-the-model = An earlier change to the model removed { $what }.
# in not_fitting, passed to Some
engine-features-does-not-fit = does not fit
# in update, passed to refuse
engine-features-that-is-not-a-feature-of = That is not a feature of the part
# in update: $word is the tool's name
engine-features-label-cannot-become-a-word-make = { $label } cannot become another kind of feature. Make a new { $word } instead.
# in call_but_only, passed to refuse
engine-features-label-is-a-sketch = { $label } is a sketch
# in call_but_only, passed to refuse
engine-features-label-is-no-feature = { $label } is not a feature
# in call_but_only, passed to refuse
engine-features-label-keeps-its-bodies-with-no = { $label } cannot be edited. It has no history.
# in set_tip, passed to refuse
engine-features-id-is-not-a-feature = { $id } is not a feature
# in set_tip, passed to refuse
engine-features-roll-back-before-which-feature = Select the feature to roll back before
# in move_feature
engine-features-lead-moves-with-row-which-uses = { $lead } can only be moved with { $row }, which uses it
# in move_feature
engine-features-lead-moves-with-the-feature-it = { $lead } can only be moved with the feature it is under
# in move_feature, passed to refuse
engine-features-last-is-not-a-row-of = { $last } is not a row of the tree to move
# in move_feature, passed to refuse
engine-features-a-run-of-rows-goes-from = A run's first row must come before its last
# in move_feature
engine-features-after-is-under-row-which-uses = { $after } is inside { $row }, which uses it. Move this after { $row }, or after a feature that comes before it.
# in move_feature
engine-features-after-is-not-a-row-of = { $after } is not in the tree
# in move_feature, passed to refuse
engine-features-base-is-always-first-in-the = { $base } is always first in the timeline
# in move_feature, passed to refuse
engine-features-nothing-goes-before-base-it-is = Nothing can be placed before { $base }
# in move_feature, passed to map_or_else
engine-features-it-does-not-build = could not be built
# in move_feature: what a refusal calls the features moved
engine-features-count-features = { $count } Features
# in move_feature, passed to mine
engine-features-lead-cannot-go-there-it-would = { $lead } cannot be moved there. It would fail: { $why }
# in move_feature, passed to mine
engine-features-what-cannot-go-there-m-would = { $what } cannot be moved there. { $feature } would fail: { $why }
# in move_feature
engine-features-what-cannot-go-there-labels-would = { $what } cannot be moved there. { $labels } would fail: { $broke }
# in suppress, passed to suppressed
engine-features-which-features-are-suppressed = Select the features to suppress
# in suppress, passed to else
engine-features-which-features-are-put-back = Select the features to unsuppress
# in suppress, passed to refuse
engine-features-the-standard-planes-axes-and-origin = The standard planes, axes and origin cannot be suppressed
# in suppress, passed to refuse
engine-features-id-keeps-the-parts-bodies-it = { $id } cannot be suppressed. It contains the part's bodies.
# in edge_refusal: a fillet's edge whose faces meet smoothly, on its row
engine-features-no-corner-to-round = no corner to round
