### Text of crates/cad-ui/src/sketch_edit.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in space_why_not, passed to Some
ui-sketch-edit-not-in-a-3d-sketch = Not available in a 3D sketch
# in space_why_not, passed to Some
ui-sketch-edit-title-is-read-on-a-plane = { $title } needs a plane. Look normal to one first.
# in space_why_not, passed to Some
ui-sketch-edit-title-does-not-hold-to-a = { $title } cannot be attached to a face
# in space_why_not, passed to Some
ui-sketch-edit-select-a-curves-end-to-hold = Select the end of a curve to attach to the face
# in space_why_not, passed to Some
ui-sketch-edit-takes-one-curves-end-and-the = Select the end of one curve, and the face
# in applied, passed to say
ui-sketch-edit-name-not-added-it-would-shrink = { $name } was not added, because it would shrink the { $kind } to a point
# in applied, passed to say: a distance or a size typed that leaves an offset nowhere to go
ui-sketch-edit-not-changed-the-offset-does-not = Not changed, because the offset does not fit. Use a smaller distance, or make the original curves larger.
# in applied, passed to Apply
ui-sketch-edit-bind = Bind
# in applied, passed to say
ui-sketch-edit-name-keeps-its-size-so-that = { $name } has a fixed size, so this dimension only measures it. To control the size of { $name }, select it and turn on { $insert }.
# in applied, passed to say
ui-sketch-edit-that-dimension-would-over-define-the = That dimension would over-define the sketch, so it was added as a driven (reference) dimension
# in applied, passed to say
ui-sketch-edit-that-dimension-measures-only-what-this = That dimension only measures geometry this sketch does not control, so it was added as a driven (reference) dimension
# in applied, passed to say
ui-sketch-edit-kept-the-measured-value = Used the measured value
# in applied, passed to Apply
ui-sketch-edit-dimension = Dimension
# in applied, passed to Apply
ui-sketch-edit-paste = Paste
# in applied, passed to say
ui-sketch-edit-over-defined-the-red-relations-and = Over-defined. The relations and dimensions in red conflict. Undo, or select one and delete it.
# in applied, passed to say
ui-sketch-edit-no-solution-found-no-shape-holds = No solution found. The relations and dimensions cannot all be satisfied. Undo, or change the last one.
# in applied, passed to say
ui-sketch-edit-invalid-relations-some-relations-cannot-apply = Some relations do not work with their geometry. Undo, or delete them.
# in leave_out_failing, passed to Apply
ui-sketch-edit-leave-out = Leave Out
# in leave_out_failing, passed to say
ui-sketch-edit-left-out-what-could-not-hold = Not added, because they could not be satisfied: { $join }
# in apply_failed
ui-sketch-edit-name-failed-message = { $name } failed: { $message }
# in revert, passed to Apply
ui-sketch-edit-revert-name = Revert { $name }
# in move_failed, passed to say
ui-sketch-edit-drag-failed-message = Drag failed: { $message }
# in start_tool, passed to Err
ui-sketch-edit-title-is-not-in-a-3d = { $title } is not available in a 3D sketch yet
# in start_tool, passed to ok_or_else
ui-sketch-edit-title-is-not-built-yet = { $title } is not available yet
# in project_elements, passed to say
ui-sketch-edit-projected-into-this-sketch-already = This is already projected into the sketch
# in project_elements, passed to apply
ui-sketch-edit-project-geometry = Project Geometry
# in intersect_elements, passed to apply
ui-sketch-edit-intersection-curve = Intersection Curve
# in drag_to, passed to record
ui-sketch-edit-drag = Drag
# in end_drag, passed to apply
ui-sketch-edit-turn-name = Turn { $name }
# The heading over where a selected copy's template is kept.
ui-sketch-edit-template = Template
# An undo step: a copy of a file's or Imbrex's template made one of the part's own. $name: the template's.
ui-sketch-edit-make-local-copy-of-name = Make Local Copy of { $name }
# An undo step: a text or a template scaled by the gizmo's circle.
ui-sketch-edit-scale-name = Scale { $name }
# in end_drag, passed to apply: a fillet's round dragged by its handle
ui-sketch-edit-fillet-radius = Fillet Radius
# in end_drag, passed to apply
ui-sketch-edit-move-dimension = Move Dimension
# in selection_actions
ui-sketch-edit-of-another-sketch = of another sketch
# in selection_actions
ui-sketch-edit-of-the-model = of the model
# in selection_actions, passed to else
ui-sketch-edit-of-the-model-and-other-sketches = from the model and other sketches
# in selection_actions, passed to act
ui-sketch-edit-project-into-this-sketch = Project into This Sketch
# in selection_actions, passed to act
ui-sketch-edit-automode-dimension = Automode Dimension
# in selection_actions
ui-sketch-edit-make-driven-reference = Make Driven (Reference)
# in selection_actions
ui-sketch-edit-make-driving = Make Driving
# in selection_actions
ui-sketch-edit-show-as-diameter = Show as Diameter
# in selection_actions
ui-sketch-edit-show-as-radius = Show as Radius
# in selection_actions
ui-sketch-edit-measure-to-the-rim-min = Measure to the Rim (Min)
# in selection_actions
ui-sketch-edit-measure-from-the-centre = Measure from the Centre
# in selection_actions, passed to act
ui-sketch-edit-break-pattern-link = Break Pattern Link
# in selection_actions, passed to act
ui-sketch-edit-explode-entities = Explode Entities
# in selection_actions, passed to act
ui-sketch-edit-toggle-construction = Toggle Construction
# in selection_actions, passed to act
ui-sketch-edit-save-as-sketch-entity-template = Save as Sketch Entity Template…
# in selection_actions, passed to act
ui-sketch-edit-delete = Delete
# in selection_actions, passed to SelectionActions
ui-sketch-edit-selected-count-selected = { $selected_count } selected
# in why_not_of, passed to i
ui-sketch-edit-the-origin = the origin
# in why_not_of
ui-sketch-edit-a-and-b = { $a } and { $b }
# in why_not_of
ui-sketch-edit-these-count = these { $count }
# in why_not_of, passed to kind
ui-sketch-edit-held-at-the-midpoint = linked at the midpoint
# in why_not_of, passed to kind
ui-sketch-edit-of-equal-curvature = of equal curvature
# in why_not_of, passed to kind
ui-sketch-edit-in-flow = in flow
# in why_not_of, passed to kind
ui-sketch-edit-on-the-plane = on the plane
# in why_not_of, passed to kind
ui-sketch-edit-on-it = on it
# in why_not_of
ui-sketch-edit-who-verb-already-relation = { $who } { $count ->
    [one] is
   *[other] are
} already { $relation }
# in why_not_of: a line or lines in a 3D sketch, $axis the letter X, Y or Z
ui-sketch-edit-the-ends-already-have-the-same = The ends of { $who } already have the same { $axis }
# in why_not_of: two or more points in a 3D sketch, $axis the letter X, Y or Z
ui-sketch-edit-who-already-have-the-same = { $who } already have the same { $axis }
# in why_not_of: a line in a 3D sketch that relations on other planes hold along an axis
ui-sketch-edit-who-would-shrink-to-a-point = This would shrink { $who } to a point
# in why_not_of: points in a 3D sketch that relations on other planes hold along an axis
ui-sketch-edit-who-would-come-to-one-point = This would move { $who } to the same point. To join them, use Coincident.
# in why_not_of
ui-sketch-edit-who-verb-k-not-relation-too = { $who } { $count ->
    [one] is
   *[other] are
} { $k }, so { $count ->
    [one] it
   *[other] they
} cannot also be { $relation }
# in why_not_of, passed to why
ui-sketch-edit-title-needs-wants = { $title } needs { $wants }
# in why_not_of, passed to relation
ui-sketch-edit-who-verb-not-this-sketchs-to = { $who } { $count ->
    [one] does
   *[other] do
} not belong to this sketch, so { $count ->
    [one] it
   *[other] they
} cannot be fixed here
# in why_not_of, passed to relation
ui-sketch-edit-who-verb-not-this-sketchs-to-2 = { $who } cannot be made { $title } here, because { $count ->
    [one] it does
   *[other] they do
} not belong to this sketch
# in why_not_of, passed to relation
ui-sketch-edit-who-verb-not-this-sketchs-title = { $who } { $count ->
    [one] does
   *[other] do
} not belong to this sketch. For { $title }, also select geometry in this sketch.
# in relation_click, passed to say
ui-sketch-edit-title-pick-wants = { $title }: select { $wants }
# in start_dimension, passed to say
ui-sketch-edit-automode-dimension-measures-one-or-two = Select one or two items for Automode Dimension
# in dimension_click, passed to say
ui-sketch-edit-automode-dimension-pick-a-line-an = Automode Dimension: select a line, an arc, a circle, or two points
# in dimension_click, passed to say
ui-sketch-edit-pick-a-second-point-or-a = Select a second point or a line to measure to
# in take_row, passed to say: a row selected in the tree that Automode Dimension cannot measure with what is selected
ui-sketch-edit-automode-dimension-cannot-measure-that = Automode Dimension cannot measure the current selection
# in take_row, passed to say: a row selected in the tree once Automode Dimension has its two picks
ui-sketch-edit-click-where-the-dimension-goes = Click where the dimension should go
# in set_dimension_kind, passed to apply
ui-sketch-edit-dimension-direction = Dimension Direction
# in set_arc_condition, passed to replace_dimensions
ui-sketch-edit-arc-condition = Arc Condition
# in set_arc_condition, passed to unwrap_or_else
ui-sketch-edit-select-a-dimension-to-an-arc = Select a dimension to an arc or circle
# in set_round_kind, passed to unwrap_or_else
ui-sketch-edit-select-a-radius-or-diameter = Select a radius or diameter
# in edit_dimension, passed to say
ui-sketch-edit-a-reference-dimension-reads-the-geometry = A reference dimension only measures. Untick Driven to set its value.
# in unlink_dimension, passed to apply
ui-sketch-edit-unlink-dimension = Unlink Dimension
# in commit_dim_edit, passed to apply
ui-sketch-edit-edit-dimension = Edit Dimension
# in scale_to_first, passed to say
ui-sketch-edit-sketch-scaled-to-its-first-dimension = Sketch scaled to its first dimension
# in toggle_driving, passed to Err
ui-sketch-edit-toggle-driven-works-on-selected-dimensions = Toggle Driven only works on dimensions. Select one first.
# in toggle_driving, passed to Err
ui-sketch-edit-that-dimension-measures-only-what-this-2 = That dimension only measures geometry this sketch does not control, so it can only be a reference
# in toggle_driving, passed to apply
ui-sketch-edit-toggle-driven = Toggle Driven
# in replace_with_template, passed to ok_or_else
ui-sketch-edit-its-origin-is-no-longer-in = The insertion point is no longer in the sketch
# in replace_with_template, passed to apply
ui-sketch-edit-replace-with-name = Replace with { $name }
# in set_template_version, passed to Err
ui-sketch-edit-that-is-not-a-copy-of = That is not a copy of a template
# in set_template_version
ui-sketch-edit-name-keeps-the-version-it-had = { $name } was not updated: { $why }
# in set_template_version, passed to map_or
ui-sketch-edit-to-version-revision = {" "}to Version { $revision }
# in set_template_version, passed to apply
ui-sketch-edit-change-name-version = Change { $name }{ $version }
# in deletion
ui-sketch-edit-that-is-not-this-sketchs-to = That belongs to the model or another sketch, so it cannot be deleted here
# in deletion, passed to else
ui-sketch-edit-select-lines-relations-or-dimensions-to = Select lines, relations or dimensions to delete
# in delete_failing, passed to Err
ui-sketch-edit-nothing-here-fails-every-relation-and = There is nothing to fix. Every relation and dimension is satisfied.
# in delete_failing, passed to apply
ui-sketch-edit-delete-what-cannot-hold = Remove Conflicts
# in delete_failing
ui-sketch-edit-made-join-driven-it-conflicted = { $join } is now driven, because it caused a conflict
# in delete_failing
ui-sketch-edit-deleted-join-it-could-not-hold = Deleted { $join }, because it could not be satisfied
# in delete_failing
ui-sketch-edit-deleted-n-relations-that-could-not = Deleted { $n } relations that could not be satisfied: { $join }
# in copy_selection
ui-sketch-edit-that-is-not-this-sketchs-to-2 = That belongs to the model or another sketch, so it cannot be copied here. Use Project to add it to this sketch.
# in copy_selection, passed to else
ui-sketch-edit-select-curves-or-points-to-copy = Select curves or points to copy
# in unlink_missing, passed to Err
ui-sketch-edit-nothing-in-this-sketch-has-lost = Everything in this sketch is still linked to the model
# in unlink_missing, passed to apply
ui-sketch-edit-unlink = Unlink
# in toggle_construction, passed to construction
ui-sketch-edit-construction-on-new-geometry-is-for = Construction is on. New geometry is only for reference.
# in toggle_construction, passed to else
ui-sketch-edit-construction-off = Construction off
# in toggle_construction, passed to apply
ui-sketch-edit-construction = Construction
# in break_pattern, passed to Err
ui-sketch-edit-select-a-patterns-copy-its-original = Select a pattern's copy, its original or its row first
# in pane, passed to then
ui-sketch-edit-this-sketch-keeps-no-copy-of = This sketch no longer contains a copy of { $name }, so its values cannot be changed
# in pane, passed to PaneChoice
ui-sketch-edit-version = Version
# in pane, passed to map
ui-sketch-edit-install-font-on-this-computer-to = Install { $font } on this computer to change this
# in pane, passed to Pane
ui-sketch-edit-text = Text
# in pane, passed to PaneText
ui-sketch-edit-type-the-text = Type the text
# in pane, passed to PaneChoice
ui-sketch-edit-font = Font
# in pane, passed to PaneChoice
ui-sketch-edit-style = Style
# in pane, passed to map
ui-sketch-edit-m-install-it-to-change-the = { $m } Install it to change the words or the style.
# in entity_fields, passed to Field
ui-sketch-edit-rotation = Rotation
# in entity_fields, passed to Field
ui-sketch-edit-scale = Scale
# in entity_fields, passed to Field
ui-sketch-edit-height = Height
# in keep_entity_entry
ui-sketch-edit-its-scale-must-be-more-than = The scale must be more than 0
# in keep_entity_entry, passed to apply
ui-sketch-edit-edit-name = Edit { $name }
# in keep_entity_words, passed to say
ui-sketch-edit-a-text-has-words-delete-takes = A text cannot be empty. Use Delete to remove it.
# in set_entity_font, passed to ok_or
ui-sketch-edit-select-a-text-first = Select a text first
# in set_entity_font, passed to Err
ui-sketch-edit-only-a-text-has-a-font = Only a text can have a font
# in set_entity_free_scale, passed to ok_or
ui-sketch-edit-select-a-sketch-entity-first = Select a sketch entity first
# in set_entity_free_scale, passed to on
ui-sketch-edit-resize-freely = Resize Freely
# in set_entity_free_scale, passed to else
ui-sketch-edit-lock-scale = Lock Scale
# in debug_apply, passed to apply
ui-sketch-edit-debug = Debug
# in explode_entities, passed to Err
ui-sketch-edit-select-a-text-to-explode = Select a text to explode
# in tool_option, passed to Err
ui-sketch-edit-no-tool-is-running = No tool is running
# in tool_option, passed to Err
ui-sketch-edit-the-tool-takes-no-name-value = The tool does not have { $name } { $value }
# in type_field, passed to Err
ui-sketch-edit-the-tool-has-no-such-field = The tool does not have that field
# in type_words, passed to Err
ui-sketch-edit-install-font-on-this-computer-to-2 = Install { $font } on this computer to change the words
# in type_words, passed to Err
ui-sketch-edit-the-tool-takes-no-words = This tool does not use text
# in edit_pattern, passed to ok_or
ui-sketch-edit-that-is-no-sketch-pattern = That is not a sketch pattern
# in undo, passed to Apply
ui-sketch-edit-undo-label = Undo { $label }
# in undo, passed to say
ui-sketch-edit-undid-label = Undid { $label }
# in undo, passed to say
ui-sketch-edit-nothing-to-undo-in-this-sketch = There is nothing to undo in this sketch
# in redo, passed to Apply
ui-sketch-edit-redo-label = Redo { $label }
# in redo, passed to say
ui-sketch-edit-redid-label = Redid { $label }
# in redo, passed to say
ui-sketch-edit-nothing-to-redo = There is nothing to redo
# in show_control_points, passed to Err
ui-sketch-edit-select-a-spline-whose-control-points = Select a spline whose control points are not shown
# in show_control_points, passed to apply
ui-sketch-edit-show-control-points = Show Control Points
# in reshape_curves
ui-sketch-edit-name-the-curve-is-not-a = { $name }: the curve is not a B-spline
# in reshape_curves, passed to say
ui-sketch-edit-name-the-curve-moved-by-up = { $name }: the curve moved by up to { $moved }
# in delete_control_points, passed to Err
ui-sketch-edit-select-the-control-points-to-delete = Select the control points to delete
# in delete_control_points, passed to ok_or
ui-sketch-edit-a-curve-keeps-its-ends-and = A curve must keep its ends and at least three control points. Drag an end instead.
# in delete_control_points, passed to reshape_curves
ui-sketch-edit-delete-control-point = Delete Control Point
# in set_curve_degree, passed to Err
ui-sketch-edit-a-curves-degree-is-start-to = The degree of a curve must be from { $start } to { $end }
# in set_curve_degree, passed to Err
ui-sketch-edit-select-a-curve-to-change-its = Select a curve to change its degree
# in set_curve_degree, passed to ok_or
ui-sketch-edit-that-curve-cannot-take-that-degree = That curve cannot have that degree
# in set_curve_degree, passed to reshape_curves
ui-sketch-edit-degree-degree = Degree { $degree }
# in toggle_combs, passed to Err
ui-sketch-edit-select-a-spline-or-curve-to = Select a spline or curve to show its curvature comb
# in check_sketch, passed to say
ui-sketch-edit-check-sketch-no-problems-found = Check Sketch: no problems found
# in check_sketch, passed to say
ui-sketch-edit-check-sketch-summary-marked-in-the = Check Sketch: { $summary } · Marked in the view
# in exit_check, passed to say
ui-sketch-edit-the-sketch-has-summary-marked-exit = The sketch has { $summary } (marked) · Use Exit Sketch again to exit anyway
# in find_intersections, passed to say
ui-sketch-edit-find-intersections-no-curves-cross = Find Intersections: no curves cross
# in find_intersections, passed to apply
ui-sketch-edit-find-intersections = Find Intersections
# in find_intersections, passed to say
ui-sketch-edit-find-intersections-n-points-where-curves = { $n ->
    [one] Find Intersections: { $n } point where curves cross
   *[other] Find Intersections: { $n } points where curves cross
}
# in commit_typing, passed to unwrap_or_else
ui-sketch-edit-not-a-value = Not a valid value
# in describe
ui-sketch-edit-held-where-the-model-crosses-the = linked where the model crosses the sketch plane
# in describe, passed to else
ui-sketch-edit-projected-from-the-model = projected from the model
# in describe, passed to return
ui-sketch-edit-geo-held-it-follows-the-model = { $geo } { $held }, so it follows the model
# in describe
ui-sketch-edit-model-of-on = { $model } of { $on }
# in geo_name, passed to H_AXIS
ui-sketch-edit-origin = Origin
# in geo_name, passed to else
ui-sketch-edit-the-vertical-axis = the vertical axis
# in geo_name
ui-sketch-edit-a-model-vertex = a model vertex
# in geo_name
ui-sketch-edit-a-model-edge = a model edge
# in geo_name
ui-sketch-edit-curve-control-point-pole = { $curve } control point { $pole }
# in geo_name
ui-sketch-edit-partial-ellipse-geo = Partial Ellipse{ $geo }
# in point_name
ui-sketch-edit-a-model-edges-centre = a model edge's centre
# in point_name
ui-sketch-edit-a-model-edges-end = a model edge's end
# in relation_title, passed to kind
ui-sketch-edit-coincident = Coincident
# in relation_title, passed to kind
ui-sketch-edit-horizontal = Horizontal
# in relation_title, passed to kind
ui-sketch-edit-vertical = Vertical
# in axis_title: a 3D sketch's Horizontal or Vertical, by the axis it runs along on its plane;
# a dock button's and a relation's name
ui-sketch-edit-along-x = Along X
# As along-x
ui-sketch-edit-along-y = Along Y
# As along-x
ui-sketch-edit-along-z = Along Z
# in describe: a 3D sketch's relation and the plane it applies on, "Along X on Top Plane"
ui-sketch-edit-title-on-plane = { $title } on { $plane }
# in relation_title, passed to kind
ui-sketch-edit-parallel = Parallel
# in relation_title, passed to kind
ui-sketch-edit-perpendicular = Perpendicular
# in relation_title, passed to kind
ui-sketch-edit-tangent = Tangent
# in relation_title, passed to kind
ui-sketch-edit-collinear = Collinear
# in relation_title, passed to kind
ui-sketch-edit-concentric = Concentric
# in relation_title, passed to kind
ui-sketch-edit-equal = Equal
# in relation_title, passed to kind
ui-sketch-edit-midpoint = Midpoint
# in relation_title, passed to kind
ui-sketch-edit-symmetric = Symmetric
# in relation_title, passed to kind
ui-sketch-edit-on-entity = On Entity
# in relation_title, passed to kind
ui-sketch-edit-fix = Fix
# in relation_title, passed to kind
ui-sketch-edit-equal-curvature = Equal Curvature
# in relation_title, passed to kind
ui-sketch-edit-flow = Flow
# in relation_title, passed to kind
ui-sketch-edit-on-plane = On Plane
# in relation_title, passed to kind
ui-sketch-edit-pattern = Pattern
# in relation_title, passed to kind
ui-sketch-edit-offset = Offset
# in relation_title, passed to kind
ui-sketch-edit-relation = Relation
# in letters, passed to Err
ui-sketch-edit-font-has-no-c-pick-another = { $font } does not contain the character “{ $c }”. Choose another font, or remove the character from the text.
# in font_missing, passed to Some
ui-sketch-edit-font-is-not-on-this-computer = { $font } is not on this computer.
# in font_missing, passed to then
ui-sketch-edit-font-has-no-style-on-this = The { $style } style of { $font } is not installed on this computer.
# A point of a sketch curve by name: "Line2 start". $name: the curve's name
ui-sketch-edit-name-start = { $name } start
# A point of a sketch curve by name: "Line2 end". $name: the curve's name
ui-sketch-edit-name-end = { $name } end
# A point of a sketch curve by name: "Arc1 centre". $name: the curve's name
ui-sketch-edit-name-centre = { $name } centre
# What a relation makes its geometry, said after "is" or "are" in "Line1 is already coincident"
ui-sketch-edit-state-coincident = coincident
# As state-coincident: "Line1 is already horizontal"
ui-sketch-edit-state-horizontal = horizontal
# As state-coincident: "Line1 is already vertical"
ui-sketch-edit-state-vertical = vertical
# As state-coincident: "Line1 and Line2 are already parallel"
ui-sketch-edit-state-parallel = parallel
# As state-coincident: "Line1 and Line2 are already perpendicular"
ui-sketch-edit-state-perpendicular = perpendicular
# As state-coincident: "Line1 and Arc1 are already tangent"
ui-sketch-edit-state-tangent = tangent
# As state-coincident: "Line1 and Line2 are already collinear"
ui-sketch-edit-state-collinear = collinear
# As state-coincident: "Arc1 and Circle1 are already concentric"
ui-sketch-edit-state-concentric = concentric
# As state-coincident: "Line1 and Line2 are already equal"
ui-sketch-edit-state-equal = equal
# As state-coincident: "these 3 are already symmetric"
ui-sketch-edit-state-symmetric = symmetric
# As state-coincident: "Line1 is already fixed"
ui-sketch-edit-state-fixed = fixed
# As state-coincident, a sketch pattern's relation: "Line2 is already pattern"
ui-sketch-edit-state-pattern = pattern
# As state-coincident, an offset's relation: "Line2 is already offset"
ui-sketch-edit-state-offset = offset
# As state-coincident, any other relation: "Line2 is already relation"
ui-sketch-edit-state-relation = relation
# in set_round_kind: the undo step that shows radius dimensions as diameters or the other way
ui-sketch-edit-diameter-radius = Diameter/Radius
# why a drawing tool does not start in a sketch of a released or committed
# version, or of a branch someone else has locked
ui-sketch-edit-this-sketch-is-open-to-look = This sketch cannot be changed
# in selection_actions: the selection's bar and menu on a bridge kept
ui-sketch-edit-edit-bridge = Edit Bridge
# A copy being saved to Imbrex: the field its version is described in, and what it says empty.
ui-sketch-edit-what-changed = What changed
ui-sketch-edit-what-is-new-in-it = Describe the changes in this version
# An undo step: every copy of a template made its newest version. $name: the template's.
ui-sketch-edit-update-name = Update { $name }
