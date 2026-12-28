### Text of crates/cad-occt/src/geom.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in check_curve_frame, passed to invalid
occt-geom-a-curves-frame-is-right-handed = a curve's frame is right-handed
# in check_frame, passed to invalid
occt-geom-a-frame-that-is-not-finite = the position or direction is not a valid number
# in check_frame, passed to invalid
occt-geom-a-frame-without-its-directions = a frame without its directions
# in check_frame, passed to invalid
occt-geom-a-frame-whose-x-runs-along = a frame whose x runs along its z
# in check_degree, passed to invalid
occt-geom-what-of-degree-degree-occt-builds = { $what } of degree { $degree }: OCCT builds up to degree { $max_degree }
# in check_weighted, passed to invalid
occt-geom-its-weights-times-its-poles-are = the weights are too different from each other to describe a curve
# in check_spline, passed to invalid
occt-geom-a-b-splines-degree-is-1 = a B-spline's degree is 1 at least
# in check_spline, passed to check_degree
occt-geom-a-b-spline = a B-spline
# in check_spline, passed to invalid
occt-geom-count-weights-for-poles-poles-a = there are { $count } weights for { $poles } control points, but each control point needs one weight
# in check_spline, passed to invalid
occt-geom-pole-i-s-weight-is-w = the weight of control point { $i } is { $w }, but it must be more than 0
# in check_spline, passed to invalid
occt-geom-a-b-spline-needs-two-knots = a B-spline needs two knots at least, each with its multiplicity
# in check_spline, passed to invalid
occt-geom-a-b-splines-knots-must-rise = a B-spline's knots must rise
# in check_spline, passed to invalid
occt-geom-a-knots-multiplicity-is-1-to = a knot's multiplicity is 1 to the degree plus 1
# in check_spline, passed to want
occt-geom-poles-poles-where-its-knots-make = there are { $poles } control points, but the knots need { $n }
# in check_spline, passed to want
occt-geom-poles-poles-where-its-knots-make-2 = there are { $poles } control points, but the knots do not match. In a degree { $degree } spline, the multiplicities must add up to the number of control points plus { $degree2 }.
# in check_spline, passed to invalid
occt-geom-its-knots-leave-it-nothing-to = the knots leave the curve without any length
# in check, passed to invalid
occt-geom-a-line-without-a-direction = a line without a direction
# in check, passed to invalid
occt-geom-a-circles-radius-must-be-above = a circle's radius must be more than 0
# in check, passed to invalid
occt-geom-an-ellipses-radii-the-major-one = the radii of an ellipse must be more than 0, and the major radius cannot be smaller than the minor radius
# in check, passed to invalid
occt-geom-a-hyperbolas-radii-both-above-0 = both radii of a hyperbola must be more than 0
# in check, passed to invalid
occt-geom-a-parabolas-focal-length-must-be = a parabola's focal length must be more than 0
# in check, passed to invalid
occt-geom-a-bezier-curve-needs-two-poles = a Bezier curve needs at least two control points
# in check, passed to check_degree
occt-geom-a-bezier-curve = a Bezier curve
# in check, passed to invalid
occt-geom-a-bezier-curves-weights-one-a = a Bezier curve needs one weight for each control point, and each must be more than 0
# in check, passed to invalid
occt-geom-a-b-spline-needs-two-poles = a B-spline needs at least two control points
# in check, passed to invalid
occt-geom-a-trimmed-curve-runs-from-a = a trimmed curve runs from a lower parameter to a higher
# in check, passed to invalid
occt-geom-a-trimmed-curve-runs-one-period = a trimmed curve runs one period of its basis at most: { $first } to { $last } is longer than { $p }
# in check, passed to invalid
occt-geom-a-trim-of-a-trimmed-curve = a trim of a trimmed curve stays within it: { $first } to { $last } is outside { $f0 } to { $l0 }
# in check, passed to invalid
occt-geom-an-offset-curve-needs-a-distance = an offset curve needs a distance and a direction
# in check, passed to invalid
occt-geom-a-radius-must-be-above-0 = a radius must be more than 0
# in check, passed to invalid
occt-geom-a-cones-radius-is-0-or = a cone's radius is 0 or more and its angle within a right angle
# in check, passed to invalid
occt-geom-a-toruss-radii-must-be-above = a torus's radii must be more than 0
# in check, passed to invalid
occt-geom-a-toruss-ring-radius-must-be = the ring radius of a torus must be larger than its tube radius, or the torus would cut into itself
# in check, passed to invalid
occt-geom-a-surfaces-poles-must-fill-its = a surface needs a full grid of control points, at least two by two
# in check, passed to check_degree
occt-geom-a-bezier-surface = a Bezier surface
# in check, passed to invalid
occt-geom-a-surfaces-poles-must-be-finite = a control point of the surface is not a valid number
# in check, passed to invalid
occt-geom-a-surfaces-weights-one-a-pole = a surface needs one weight for each control point, and each must be more than 0
# in check, passed to invalid
occt-geom-a-surface-of-revolution-needs-its = a surface of revolution needs its axis
# in check, passed to invalid
occt-geom-a-surface-of-extrusion-needs-its = a surface of extrusion needs its direction
# in check, passed to invalid
occt-geom-an-offset-surface-needs-a-distance = an offset surface needs a distance
# in check, passed to invalid
occt-geom-a-trimmed-surfaces-bounds-run-low = a trimmed surface's bounds run low to high
