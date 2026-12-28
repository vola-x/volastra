### Text of crates/cad-engine/src/measuring.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in that
engine-measuring-that-face = That face
# in that
engine-measuring-that-edge = That edge
# in that
engine-measuring-that-vertex = That vertex
# in that
engine-measuring-that = That
# in element_of, passed to ok_or_else
engine-measuring-pick-a-face-an-edge-or = Select a face, an edge or a vertex
# in element_of, passed to ok_or_else
engine-measuring-element-is-no-longer-on-the = { $element } is no longer on the part. Select it again.
# in named, passed to Err
engine-measuring-label-is-not-an-axis-or = { $label } is not an axis or a plane. Select an edge, a face or an axis.
# in named, passed to Err
engine-measuring-label-has-nothing-built-yet = { $label } does not have any geometry yet
# in named
engine-measuring-what-it-is-placed-by-is = The geometry it references no longer exists
# in named, passed to Err
engine-measuring-body-is-not-an-axis-or = { $body } is not an axis or a plane. Select an edge, a face or an axis.
# in named, passed to Err
engine-measuring-that-curve-is-no-longer-in = That curve is no longer in { $label }. Select it again.
# in named, passed to Err
engine-measuring-that-point-is-no-longer-in = That point is no longer in { $label }. Select it again.
# in named
engine-measuring-that-reference-did-not-build-or = That reference failed or no longer exists. Fix it or select another.
# in named
engine-measuring-that-word-is-one-label-makes = That { $word } is made by { $label }. Select one that existed before it.
# in named, passed to Err
engine-measuring-nothing-is-built-through-label = The part is empty at { $label }
# in unit, passed to Err
engine-measuring-that-direction-has-no-length = That direction does not have a length
# in line_of, passed to Err
engine-measuring-that-is-a-point-pick-a = That is a point. Select a straight edge, an axis or a plane.
# in line_of, passed to Err
engine-measuring-label-is-a-point-pick-a = { $label } is a point. Select a straight edge, an axis or a plane.
# in point_of, passed to Err
engine-measuring-that-curve-is-not-a-point = That curve is not a point. Select a point, a vertex or a circle.
# in point_of, passed to Err
engine-measuring-label-is-not-a-point-pick = { $label } is not a point. Select a vertex, a point or a circle.
# in point_of, passed to Err
engine-measuring-that-edge-is-not-a-point = That edge is not a point. Select a vertex, a point or a circle.
# in point_of, passed to Err
engine-measuring-that-face-is-not-a-point = That face is not a point. Select a vertex, a point or a circle.
# in place
engine-measuring-what-is-neither-a-line-nor = { $what } is neither a line nor a point
# in flat_shape, passed to refuse
engine-measuring-that-is-not-on-the-flat = That geometry no longer exists on the flat pattern. Select it again.
# in element_shape, passed to refuse
engine-measuring-pick-an-edge-or-a-vertex = Select an edge or a vertex of the curve
# in element_shape, passed to refuse
engine-measuring-id-has-no-element = { $id } does not have { $element }
# in element_shape, passed to RpcError
engine-measuring-label-has-no-shape = { $label } does not have any geometry
# in element_shape, passed to refuse
engine-measuring-that-word-is-no-longer-there = That { $word } no longer exists
# in distance, passed to RpcError
engine-measuring-the-distance-could-not-be-measured = The distance could not be measured
# in weigh, passed to RpcError
engine-measuring-the-part-could-not-be-weighed = The part's mass could not be calculated
