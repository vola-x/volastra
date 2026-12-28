### Text of crates/cad-features/src/attach.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in needs, passed to m
features-attach-offset-takes-one-plane-or-flat = Select one plane or flat face for Offset
# in needs
features-attach-parallel-through-a-point-takes-a = Select a plane or flat face and a vertex for Parallel through a point
# in needs, passed to m
features-attach-three-points-takes-three-vertices = Select three vertices for Three points
# in needs, passed to m
features-attach-line-and-point-takes-a-straight = Select a straight edge and a vertex for Line and point
# in needs
features-attach-normal-to-a-curve-takes-a = Select a curve for Normal to a curve, and a vertex on it if not at its start
# in needs, passed to m
features-attach-tangent-takes-a-curved-face-and = Select a curved face and a vertex on it for Tangent
# in needs, passed to m
features-attach-angle-takes-a-plane-or-flat = Select a plane or flat face and a straight edge in it for Angle
# in needs, passed to m
features-attach-mid-plane-takes-two-parallel-planes = Select two parallel planes or flat faces for Mid-plane
# in needs, passed to m
features-attach-two-planes-or-flat-faces = Two planes or flat faces
# in needs, passed to m
features-attach-a-straight-edge-or-a-sketchs = A straight edge or a sketch's line
# in needs, passed to m
features-attach-a-round-face-or-a-circular = A round face or a circular edge
# in needs, passed to m
features-attach-two-vertices-or-points = Two vertices or points
# in needs, passed to m
features-attach-a-vertex-or-a-point = A vertex or a point
# in needs, passed to m
features-attach-a-circle-or-an-arc = A circle or an arc
# in needs, passed to m
features-attach-a-face = A face
# in plan, passed to Err
features-attach-that-edge-is-not-straight-pick = That edge is not straight. Select a straight edge.
# in plan, passed to Err
features-attach-angle-takes-a-flat-face-and = Select a flat face and an edge on it for Angle
# in place, passed to ok_or
features-attach-that-face-has-no-circular-edge = That face does not have a circular edge to use as an axis
# in place, passed to Err
features-attach-it-cannot-be-placed-one-of = The position could not be calculated. Check the variables it uses.
# in angle_to_face, passed to ok_or
features-attach-that-edge-has-no-length-pick = That edge has no length. Select another.
# in angle_to_face, passed to ok_or
features-attach-that-edge-is-not-in-the = That edge is not in the face
