### Text of crates/cad-gcs/src/lib.rs, moved unchanged.
### Each message's comment names the function it is in and what it is passed to.

# in solve_report, a failed solve's message (FAILED)
gcs-lib-the-solver-could-not-find-a = The solver could not find a solution; the last change probably over-constrains the sketch.
# in malformed_message: the first malformed relation, how many more, and
# what its kind relates; $kind is the relation's kind, $more how many more
gcs-lib-relation-cannot-apply-to-what = Relation { $id } is not valid{ $more ->
        [0] {""}
        [one] {" "}(and one more)
       *[other] {" "}(and { $more } more)
    }: { $kind ->
        [coincident] a coincident relation needs two points.
        [horizontal] a horizontal relation needs a line, or two points.
        [vertical] a vertical relation needs a line, or two points.
        [parallel] a parallel relation needs two lines.
        [perpendicular] a perpendicular relation needs two lines, a line and an arc or circle, or a point and a curve, away from a centre.
        [tangent] a tangent relation needs two curves, or a point and a curve, away from a centre.
        [collinear] a collinear relation needs two lines.
        [concentric] a concentric relation needs two arcs, circles or ellipses, by their edges or centres.
        [curvature] an equal curvature needs a curve's end and another's end or edge, of a line only with a spline.
        [flow] a flow needs a curve's end and another's end or edge, in a 3D sketch.
        [on-plane] an on plane relation needs a point or a curve and a plane, in a 3D sketch.
        [equal] an equal relation needs two lines, two arcs or circles, or two ellipses.
        [midpoint] a midpoint relation needs a point and a line.
        [symmetric] a symmetric relation needs two points and the line or point between them.
        [point-on-curve] a point on a curve needs a point and a curve; two points are made one by coincident.
        [fix] a fix needs a curve.
        [pattern] a pattern's copy needs a curve, its copy of the same kind, and a step line or arc.
        [offset] an offset needs a curve and its offset (a line's a line, an arc's an arc, a spline's or an ellipse's a spline), or a corner and its round.
        [distance] a distance needs a line or an arc, two points, a point and a curve, or two rims.
        [distance-x] a horizontal distance needs a line, a point, or two points.
        [distance-y] a vertical distance needs a line, a point, or two points.
        [radius] a radius needs an arc or a circle.
        [diameter] a diameter needs an arc or a circle, or a point and a centreline.
        [angle] an angle needs a line or an arc, two lines, or two lines' ends.
       *[internal-alignment] a curve's own relation needs what its curve shows.
    }
