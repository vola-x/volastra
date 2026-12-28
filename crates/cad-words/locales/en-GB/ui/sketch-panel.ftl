### Text of crates/cad-ui/src/sketch_panel.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in item_name
ui-sketch-panel-origin = Origin
# in constraint_row, passed to child
ui-sketch-panel-delete = Delete
# in missing_row, passed to of
ui-sketch-panel-else-of-of = { $else } of { $of }
# in missing_row, passed to vertex
ui-sketch-panel-vertex = Vertex
# in missing_row, passed to else
ui-sketch-panel-edge = Edge
# in missing_row, passed to vertex
ui-sketch-panel-a-model-vertex = A model vertex
# in missing_row, passed to else
ui-sketch-panel-a-model-edge = A model edge
# in missing_row
ui-sketch-panel-nothing-holds-to-it = Nothing is linked to it
# in missing_row, passed to else
ui-sketch-panel-holds-join = Linked: { $join }
# in missing_row, passed to child
ui-sketch-panel-unlink = Unlink
# in sections, passed to heading
ui-sketch-panel-missing-geometry = Missing geometry
# in sections, passed to note
ui-sketch-panel-the-model-no-longer-has-what = The geometry these were linked to is no longer in the model, or no longer crosses the plane. Click a row to select what is linked to it. Unlink frees it where it is.
# in sections, passed to kind
ui-sketch-panel-length-tab-for-the-angle = length, Tab for the angle
# in sections, passed to kind
ui-sketch-panel-major-radius-then-the-minor-radius = major radius, then the minor radius
# in sections, passed to kind
ui-sketch-panel-radius-then-the-angle-it-sweeps = radius, then the angle it sweeps
# in sections, passed to kind
ui-sketch-panel-length-then-the-width = length, then the width
# in sections, passed to kind
ui-sketch-panel-radius-tab-for-the-sides-and = radius, Tab for the sides and the angle
# in sections, passed to kind
ui-sketch-panel-height-tab-for-the-angle = height, Tab for the angle
# in sections, passed to kind
ui-sketch-panel-width-tab-for-the-height = width, Tab for the height
# in sections, passed to kind
ui-sketch-panel-radius-kept-for-the-next-corner = radius, also used for the next corner
# in sections, passed to kind
ui-sketch-panel-distance-back-along-each-line = distance back along each line
# in sections, passed to kind
ui-sketch-panel-spacing-tab-for-the-angle-and = spacing, Tab for the angle and the number of instances
# in sections, passed to kind
ui-sketch-panel-count-tab-for-the-angle = number of instances, Tab for the angle
# in sections, passed to kind
ui-sketch-panel-rotation-tab-for-the-scale-and = rotation, Tab for the scale and the template's values
# in sections, passed to checkbox
ui-sketch-panel-for-construction = For construction
# in sections, passed to checkbox
ui-sketch-panel-add-relations-automatically = Add relations automatically
# in sections, passed to checkbox
ui-sketch-panel-hold-to-skip = hold ⌘ to skip
# in sections, passed to Bridge
ui-sketch-panel-click-where-it-starts-and-where = Click the start and the end on edges, curves or faces. Then drag a diamond along its edge, or an arrow to change the tension. Tab changes how the end under the pointer meets: Contact, Tangent, Curvature or Flow. Relations hold the ends in place. Delete one to free its end.
# in sections
ui-sketch-panel-click-the-curves-it-works-on = Select the curves to use.
# in sections, passed to else
ui-sketch-panel-click-to-place-its-points-dimension = Click to place the points, then add dimensions.
# in sections, passed to else
ui-sketch-panel-type-a-number-while-drawing-to = Type a number while you draw to set the { $fields }. You can also type =name to use a variable. Typed values become dimensions.
# in sections
ui-sketch-panel-automode-dimension = {" "}· Automode Dimension
# in sections, passed to heading
ui-sketch-panel-automode-dimension-2 = Automode Dimension
# in sections, passed to note
ui-sketch-panel-pick-a-line-for-its-length = Select a line for its length, an arc for its radius, a circle for its diameter, two points for their distance, or a point and a line or two lines for their distance or angle. An arc or circle is measured from its centre, or from its rim if you Shift-click it. Then click to place the dimension. If the geometry is already defined, a reference dimension is added.
# in sections, passed to value_row
ui-sketch-panel-type = Type
# in sections, passed to value_row
ui-sketch-panel-measures = Measures
# in sections, passed to note
ui-sketch-panel-click-empty-space-to-place-it = Click empty space to place the dimension. For two points at an angle, place it above or below for a horizontal distance, or beside them for a vertical one.
# in sections, passed to heading
ui-sketch-panel-add-title = Add { $title }
# in sections
ui-sketch-panel-pick-wants-it-applies-as-soon = Select { $wants }. The relation is added when the selection is complete. Keep selecting to add more, and press { $k } when you are done.
# in sections
ui-sketch-panel-pick-wants-it-applies-as-soon-2 = Select { $wants }. The relation is added when the selection is complete. Keep selecting to add more.
# in sections, passed to else
ui-sketch-panel-pick-wants-it-applies-as-soon-3 = Select { $wants }. The relation is added when the selection is complete.
# in sections
ui-sketch-panel-project-geometry = {" "}· Project Geometry
# in sections, passed to heading
ui-sketch-panel-project-geometry-2 = Project Geometry
# in sections, passed to note
ui-sketch-panel-click-an-edge-or-vertex-of = Select an edge or vertex of the model to add it to the sketch, or a face or body to add all its edges. They are added as construction geometry linked to the model.
# in sections
ui-sketch-panel-intersection-curve = {" "}· Intersection Curve
# in sections, passed to heading
ui-sketch-panel-intersection-curve-2 = Intersection Curve
# in sections
ui-sketch-panel-click-a-face-or-a-body = Select a face, or a body in the Outliner, to add the curves where it crosses the sketch plane. They stay linked to the model. Enter uses every body, and { $k } ends.
# in sections
ui-sketch-panel-click-a-face-or-a-body-2 = Select a face, or a body in the Outliner, to add the curves where it crosses the sketch plane. They stay linked to the model. Enter uses every body.
# in sections, passed to heading
ui-sketch-panel-dimension-id = Dimension { $id }
# in sections, passed to child
ui-sketch-panel-value = Value
# in sections, passed to button
ui-sketch-panel-show-variable = Show Variable
# in sections
ui-sketch-panel-it-follows-a-variable-that-varies = This uses a variable that is different in each configuration, so it cannot be typed here.
# in sections
ui-sketch-panel-it-follows-a-variable-click-the = This uses a variable. Click the value, or double-click it in the view, to change its expression.
# in sections, passed to driving
ui-sketch-panel-click-the-value-or-double-click = Click the value, or double-click it in the view, to type a new one, such as 40, 1/2in or =60/2.
# in sections, passed to else
ui-sketch-panel-a-reference-dimension-reads-the-geometry = This is a reference dimension, so it only measures. Untick Driven to set its value.
# in sections, passed to checkbox
ui-sketch-panel-driven-reference-only = Driven (reference only)
# in sections, passed to note
ui-sketch-panel-and-count-more = and { $count } more
# in sections, passed to heading
ui-sketch-panel-selected-count-selected = { $selected_count } selected
# in sections, passed to heading
ui-sketch-panel-degree = Degree
# in sections, passed to note
ui-sketch-panel-raising-keeps-the-shape-lowering-approximates = Raising the degree keeps the shape. Lowering it approximates the shape and tells you how much it changed.
# in sections, passed to heading
ui-sketch-panel-add-relation = Add relation
# in sections, passed to note
ui-sketch-panel-what-this-was-copied-from-is = The geometry this was projected from is no longer in the model, so it no longer updates. To keep it, unlink it under Missing geometry. Otherwise delete it.
# in sections, passed to note
ui-sketch-panel-held-where-the-model-crosses-the = This is where the model crosses the sketch plane, so it follows the model. Delete its On Intersection relation to free it.
# in sections, passed to note
ui-sketch-panel-projected-from-the-model-it-follows = This is projected from the model, so it follows the model and is fully defined. Delete its On Edge relation to free it.
# in sections, passed to note
ui-sketch-panel-a-patterns-copy-it-follows-its = This is a pattern's copy, so it follows the original. Use Break Pattern Link to change it separately.
# in sections, passed to child
ui-sketch-panel-break-pattern-link = Break Pattern Link
# in sections, passed to note
ui-sketch-panel-an-offset-it-follows-the-curve = This is an offset, so it follows the original curve at a fixed distance. Delete its Offset relation to change it separately.
# in sections, passed to note
ui-sketch-panel-its-ends-are-held-to-what = The ends are attached to the geometry they are on, and follow it when the model changes. Delete a relation below to free an end.
# in sections, passed to heading
ui-sketch-panel-existing-relations = Existing relations
# in sections, passed to heading
ui-sketch-panel-curvature-comb = Curvature Comb
# in sections, passed to value_row
ui-sketch-panel-scale = Scale
# in sections
ui-sketch-panel-shorter = Shorter
# in sections
ui-sketch-panel-longer = Longer
# in sections, passed to value_row
ui-sketch-panel-density = Density
# in sections
ui-sketch-panel-fewer = Fewer
# in sections
ui-sketch-panel-more = More
# in sections, passed to note
ui-sketch-panel-teeth-stand-away-from-the-centre = The comb is longer where the curve is tighter. Use Curvature Comb on the same curve again to hide it.
# in sections, passed to banner
ui-sketch-panel-hold-red-geometry-is-not-solved = { $hold } Red geometry could not be solved. Delete one below or { $undo }.
# in sections
ui-sketch-panel-n-items-cannot-all-hold = { $n ->
    [0] Some relations conflict.
    [1] One item conflicts with the rest.
   *[other] { $n } items conflict.
}
# in sections, passed to banner
ui-sketch-panel-no-solution-found = No solution found
# in sections, passed to banner
ui-sketch-panel-no-shape-holds-every-relation-and = The relations and dimensions cannot all be satisfied. Red geometry could not be solved. Change or delete the last change, or { $undo }.
# in sections, passed to banner
ui-sketch-panel-invalid-relations = Invalid relations
# in sections, passed to banner
ui-sketch-panel-relation-cannot-apply-to-what-they = { $n ->
    [0] Some relations do not work with their geometry. Delete them below or { $undo }.
    [one] { $n } relation does not work with its geometry. Delete it below or { $undo }.
   *[other] { $n } relations do not work with their geometry. Delete them below or { $undo }.
}
# in sections, passed to banner
ui-sketch-panel-empty-sketch = Empty sketch
# in sections, passed to banner
ui-sketch-panel-draw-with-line-or-rectangle-relations = Draw with { $line } or { $rectangle }, then add relations and dimensions.
# in sections, passed to with_key
ui-sketch-panel-line = Line
# in sections, passed to with_key
ui-sketch-panel-corner-rectangle = Corner Rectangle
# in sections, passed to banner
ui-sketch-panel-fully-defined = Fully defined
# in sections, passed to banner
ui-sketch-panel-nothing-can-move-ready-for-a = Nothing can move. The sketch is ready for a feature.
# in sections, passed to banner
ui-sketch-panel-dof-degree-else-of-freedom-left = { $dof } { $dof ->
    [one] degree
   *[other] degrees
} of freedom left. Blue geometry can still move. Drag it to see how, then add dimensions or relations to fix it.
# in sections, passed to heading
ui-sketch-panel-solver = Solver
# in sections, passed to value_row
ui-sketch-panel-degrees-of-freedom = Degrees of freedom
# in sections, passed to value_row
ui-sketch-panel-relations = Relations
# in sections, passed to value_row
ui-sketch-panel-dimensions = Dimensions
# in sections, passed to guessed
ui-sketch-panel-likely-cause = Likely cause
# in sections, passed to malformed
ui-sketch-panel-invalid = Invalid
# in sections, passed to else
ui-sketch-panel-conflicts = Conflicts
# in sections, passed to guessed
ui-sketch-panel-the-solver-did-not-say-which = The conflicting items could not be found, but the last change is the likely cause. Delete it or { $undo }.
# in sections, passed to malformed
ui-sketch-panel-deleting-these-lets-the-sketch-solve = Delete these so that the sketch can be solved again. Hover over a row to see its entities.
# in sections, passed to else
ui-sketch-panel-deleting-any-one-of-these-fixes = Delete any one of these to fix the sketch. Hover over a row to see its entities.
# in sections, passed to key_does
ui-sketch-panel-undoes-label = undoes { $label }
# in sections, passed to Some
ui-sketch-panel-discard-drops-the-whole-session = Discard removes everything you have done since you opened the sketch
# in round_choices, passed to row
ui-sketch-panel-shown-as = Shown as
# in round_choices, passed to new
ui-sketch-panel-diameter = Diameter
# in round_choices, passed to new
ui-sketch-panel-radius = Radius
# in round_choices, passed to row
ui-sketch-panel-arc-condition = Arc condition
# in round_choices, passed to new
ui-sketch-panel-centre = Centre
# in round_choices, passed to tip
ui-sketch-panel-from-the-arcs-or-circles-centre = From the arc's or circle's centre
# in round_choices, passed to tip
ui-sketch-panel-from-its-rim-where-it-comes = From the nearest point on its rim
# in sections, passed to with_key
ui-sketch-panel-undo = undo
# in sections, passed to key_does
ui-sketch-panel-exits = exits
# in sections, passed to banner
ui-sketch-panel-over-defined = Over-defined
# in sections, passed to banner
ui-sketch-panel-under-defined = Under-defined
# in round_choices, passed to new
ui-sketch-panel-min = Min
# What typing sets while a circle or a three point arc is drawn: "Type a number while drawing to set the radius"
ui-sketch-panel-field-radius = radius
# As field-radius, for Offset: "… to set the distance"
ui-sketch-panel-field-distance = distance
# As field-radius, for Rotate: "… to set the angle"
ui-sketch-panel-field-angle = angle
# As field-radius, for Scale: "… to set the scale"
ui-sketch-panel-field-scale = scale

# The same panel for a sketch only looked at: the document is released,
# committed or locked by someone else, so nothing says how to change it.
# under No solution found
ui-sketch-panel-no-shape-looked-at = The relations and dimensions cannot all be satisfied.
# under Invalid relations
ui-sketch-panel-relations-looked-at = { $n ->
    [0] Some relations do not work with their geometry.
    [one] { $n } relation does not work with its geometry.
   *[other] { $n } relations do not work with their geometry.
}
# under Empty sketch
ui-sketch-panel-nothing-drawn = This sketch is empty.
# under Under defined
ui-sketch-panel-freedom-looked-at = { $dof } { $dof ->
    [one] degree
   *[other] degrees
} of freedom left. Blue geometry can still move.
# under the list of what conflicts
ui-sketch-panel-hover-a-row = Hover over a row to see its entities.
