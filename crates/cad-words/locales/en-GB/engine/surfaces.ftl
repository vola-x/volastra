### Text of crates/cad-engine/src/surfaces.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in curve3d, passed to refuse
engine-surfaces-label-is-made-after-it-so = { $label } comes later in the tree, so it cannot be used here
# in curve3d, passed to refuse
engine-surfaces-pick-label-s-edge-label-edge1 = Select the edge { $label }:Edge1. The ends of { $label } cannot be selected on their own.
# in curve3d, passed to refuse
engine-surfaces-that-curve-did-not-build-fix = That curve could not be built. Fix it or select another.
# in curve3d, passed to refuse
engine-surfaces-that-edge-is-not-on-the = That edge no longer exists on the curve. Select it again.
# in guide_pick, passed to refuse
engine-surfaces-a-guide-is-a-curve-or = A guide must be a curve or a point
# in feature_of_call, passed to refuse
engine-surfaces-a-projected-curve-takes-two-sketches = Select two sketches
# in feature_of_call, passed to refuse
engine-surfaces-id-is-not-a-sketch = { $id } is not a sketch
# in feature_of_call, passed to refuse
engine-surfaces-a-projected-curve-takes-two-different = Select two different sketches
# in feature_of_call, passed to refuse
engine-surfaces-label-of-comes-after-it = { $feature } comes later in the tree
# in feature_of_call, passed to refuse
engine-surfaces-pick-where-the-curve-starts-and = Click where the curve starts and ends
# in met_words, passed to Some
engine-surfaces-passed-through = Passed through
# in met_words, passed to Some
engine-surfaces-runs-free-from-its-end = Not held at its end, { $distance } mm from the next edge
# in met_words, passed to Some
engine-surfaces-no-face-beside-it-it-can = Only Contact works here, because there is no neighbouring face
# in met_words, passed to Some
engine-surfaces-tangent-within-a = Tangent within { $angle }°
# in met_words, passed to curvature
engine-surfaces-tangent-within-a-curvature-within-max = Tangent within { $angle }°, curvature within { $max }/mm
# in placed, passed to Some
engine-surfaces-out-of-reach = out of reach
# in placed, passed to Some
engine-surfaces-passes-within-g-mm-not-w = Passes within { $distance } mm, instead of { $relax } mm
# in placed, passed to Some
engine-surfaces-passes-within-g-mm = Passes within { $distance } mm
# in placed, passed to Some
engine-surfaces-missed-by-g-mm = missed by { $distance } mm
# in not_curve, passed to refuse: a pick in a curve's box that is no curve; $ask: what the box asks for, a tool's prompt
engine-surfaces-that-is-not-a-curve-or-ask = That is not a curve or an edge: { LOWER_FIRST($ask) }
# in not_curve, passed to refuse: as above, where the box asks nothing
engine-surfaces-that-is-not-a-curve-or = That is not a curve or an edge
# in met_words, a curve's row's problem: $gap and $within in mm
engine-surfaces-the-surface-misses-it-by-up = The surface is up to { $gap } mm away. It must be within { $within } mm.
# in met_words, a curve's row's problem: $angle and $within in degrees
engine-surfaces-the-surface-turns-up-to-from = The surface turns up to { $angle }° from the face beside it. Tangent allows { $within }°.
