### Text of crates/cad-ui/src/drawing_edit.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in label, passed to self
ui-drawing-edit-sheets = Sheets
# in label, passed to self
ui-drawing-edit-views = Views
# in label, passed to self
ui-drawing-edit-linear-dimensions = Linear Dimensions
# in label, passed to self
ui-drawing-edit-angular-dimensions = Angular Dimensions
# in label, passed to self
ui-drawing-edit-radius-and-diameter = Radius and Diameter
# in label, passed to self
ui-drawing-edit-notes = Notes
# in label, passed to self
ui-drawing-edit-centre-marks-and-lines = Centre Marks and Lines
# in label, passed to self
ui-drawing-edit-sketch-geometry = Sketch Geometry
# in label, passed to self
ui-drawing-edit-boms-and-balloons = BOMs and Balloons
# in title, passed to self
ui-drawing-edit-automode-dimension = Automode Dimension
# in title, passed to self
ui-drawing-edit-horizontal-dimension = Horizontal Dimension
# in title, passed to self
ui-drawing-edit-vertical-dimension = Vertical Dimension
# in title, passed to self
ui-drawing-edit-aligned-dimension = Aligned Dimension
# in title, passed to self
ui-drawing-edit-radius-dimension = Radius Dimension
# in title, passed to self
ui-drawing-edit-diameter-dimension = Diameter Dimension
# in title, passed to self
ui-drawing-edit-angle-dimension = Angle Dimension
# in title, passed to self
ui-drawing-edit-model-view = Model View
# in title, passed to self
ui-drawing-edit-flat-pattern-view = Flat Pattern View
# in title, passed to self
ui-drawing-edit-projected-view = Projected View
# in title, passed to self
ui-drawing-edit-section-view = Section View
# in title, passed to self
ui-drawing-edit-detail-view = Detail View
# in title, passed to self
ui-drawing-edit-note = Note
# in title, passed to self
ui-drawing-edit-add-leader = Add Leader
# in title, passed to self
ui-drawing-edit-centre-mark = Centre Mark
ui-drawing-edit-hole-callout = Hole Callout
# in title, passed to self
ui-drawing-edit-centreline = Centreline
# in title, passed to self
ui-drawing-edit-intersection-point = Intersection Point
# in title, passed to self
ui-drawing-edit-balloon = Balloon
# in title, passed to self
ui-drawing-edit-move = Move
# in label
ui-drawing-edit-move-view = Move View
# in label
ui-drawing-edit-move-annotation = Move Annotation
# in label
ui-drawing-edit-move-in-sheet-template = Move in Sheet Template
# in label
ui-drawing-edit-move-items = Move Items
ui-drawing-edit-the-view-is-still-projecting-dimensions = The view is still loading. Dimensions can be added when it is ready.
ui-drawing-edit-nudge = Nudge
# in pending_label
ui-drawing-edit-projecting = Projecting…
# in pending_label
ui-drawing-edit-updating = Updating…
# in on_project_failed
ui-drawing-edit-a-preview = A preview
# in on_project_failed
ui-drawing-edit-first-and-count-more = { $first } and { $count } more
# in on_project_failed, passed to say
ui-drawing-edit-who-could-not-be-drawn-message = { $who } could not be drawn: { $message }
# in set_view_configuration, passed to change
ui-drawing-edit-show-configuration = Show Configuration
# in add_model, passed to change
ui-drawing-edit-add-model = Add Model
# in direction_name, passed to named
ui-drawing-edit-name-view = { $name } View
# in cancel_projection, passed to change
ui-drawing-edit-cancel-view = Cancel View
# in queue_refs, passed to say
ui-drawing-edit-label-is-closed-what-you-add = { $label } is closed. What you add will update when it is opened again.
# in on_resolved, passed to say
ui-drawing-edit-newly-lost-reference-are-lost-the = { $newly_lost ->
    [one] { $newly_lost } reference was lost because the model changed
   *[other] { $newly_lost } references were lost because the model changed
}
# in drop_from_sketch, passed to SketchSolve
ui-drawing-edit-delete = Delete
# in start_dimension, passed to say
ui-drawing-edit-those-two-make-no-dimension-the = Unable to add a dimension between those two. Select a different second edge or point.
# in place_model_view, passed to say
ui-drawing-edit-this-drawing-shows-no-model-add = This drawing does not contain a model. Add one first.
# in click_projected, passed to say
ui-drawing-edit-a-flat-pattern-is-drawn-as = A view cannot be projected from a flat pattern. Select a view of the part.
# in click_projected, passed to say
ui-drawing-edit-pick-the-view-to-project-from = Select the view to project from
# in click_projected, passed to say
ui-drawing-edit-move-out-of-the-view-to = Move the pointer out of the view to choose a direction
# in click_section, passed to say
ui-drawing-edit-a-flat-pattern-is-drawn-as-2 = A flat pattern cannot be cut in a section. Select a view of the part.
# in click_section, passed to say
ui-drawing-edit-click-in-the-view-to-cut = Click in the view to cut, where the cut line should start
# in click_detail, passed to say
ui-drawing-edit-click-in-the-view-to-enlarge = Click in the view to enlarge
# in click_dimension, passed to say
ui-drawing-edit-click-an-edge-a-vertex-or = Select an edge, a vertex or a circle to dimension
# in click_dimension, passed to change
ui-drawing-edit-dimension = Dimension
# in click_leader_note, passed to say
ui-drawing-edit-click-the-note-to-add-a = Select the note to add a leader to
# in click_centre_mark, passed to say
ui-drawing-edit-click-a-circle-or-an-arc = Select a circle or an arc
# in click_centre_mark, passed to say
ui-drawing-edit-centre-marks-go-on-circles-and = Centre marks can only be added to circles and arcs
# the Hole Callout tool's first step, and what it says when a click is on no circle
ui-drawing-edit-select-the-edge-of-a-hole = Select the edge of a hole
# the Hole Callout tool's box, for the hole it is on
ui-drawing-edit-hole = Hole
# the Hole Callout tool's second step, while the engine is asked what the hole is
ui-drawing-edit-reading-the-hole = Reading the hole…
# the Hole Callout tool: the circle selected is not a hole that a Hole feature made
ui-drawing-edit-callouts-go-on-holes = Callouts can only be added to holes made with the Hole Wizard. Use a diameter dimension here.
# the Hole Callout tool: the part it was used on is not open, and its file was not found; $label the part's name
ui-drawing-edit-open-it-for-a-callout = { $label } is closed. Open it to add a hole callout.
# in click_centreline, passed to say
ui-drawing-edit-click-two-circles-or-two-edges = Select two circles, or two edges
# in click_intersection, passed to say
ui-drawing-edit-click-a-straight-edge = Select a straight edge
# in click_intersection, passed to say
ui-drawing-edit-the-second-edge-must-be-in = The second edge must be in the same view as the first
# in place_intersection, passed to say
ui-drawing-edit-those-edges-are-parallel-they-never = Those edges are parallel, so they never meet
# in start_reattach, passed to say
ui-drawing-edit-nothing-is-lost-every-reference-holds = No references are missing
# in next_reattach_candidate, passed to say
ui-drawing-edit-nothing-like-it-is-left-in = No matching geometry was found in this view. Select what to measure instead.
# in reattach_was, passed to unwrap_or_else
ui-drawing-edit-what-it-measured = the geometry it measured
# in reattach_was, passed to unwrap_or_else
ui-drawing-edit-the-model = the model
# in reattach_was
ui-drawing-edit-what-split-in-count-by-a = { $what } split into { $count } by a change to { $model }
# in reattach_was
ui-drawing-edit-what-gone-from-model = { $what }, no longer in { $model }
# in reattach_ask
ui-drawing-edit-click-the-edge-or-point-it = Select the edge or point to measure instead
# in reattach_ask
ui-drawing-edit-click-the-edge-or-point-it-2 = Select the edge or point it should point at instead
# in reattach_to, passed to say
ui-drawing-edit-re-attached-more-are-lost = Attached. Others are still missing.
# in release, passed to grip
ui-drawing-edit-cut-line-length = Cut Line Length
# in release, passed to grip
ui-drawing-edit-cut-again = Cut Again
# in release, passed to grip
ui-drawing-edit-detail-size = Detail Size
# in release, passed to grip
ui-drawing-edit-move-leader-tip = Move Leader Tip
# in release, passed to grip
ui-drawing-edit-move-leader-bend = Move Leader Bend
# in release, passed to grip
ui-drawing-edit-resize = Resize
# in release, passed to push_undo
ui-drawing-edit-move-label = Move Label
# in release, passed to push_undo
ui-drawing-edit-move-sheet = Move Sheet
# in release, passed to drag
ui-drawing-edit-move-detail = Move Detail
# in grab, passed to say
ui-drawing-edit-what-is-selected-is-locked-unlock = The selected items are locked. Unlock them in the Outliner to move them.
# in paste, passed to say
ui-drawing-edit-a-template-has-one-sheet-for = A template can only have one sheet for each paper size and orientation. Select the copy's in New Sheet.
# in paste, passed to push_undo
ui-drawing-edit-paste = Paste
# in row_label, passed to kind
ui-drawing-edit-note-unwrap-or = Note: { $unwrap_or }
# in row_label
ui-drawing-edit-balloon-text-comp = Balloon { $text } · { $comp }
# in toggle_hidden_selected, passed to show
ui-drawing-edit-show = Show
# in toggle_hidden_selected, passed to else
ui-drawing-edit-hide = Hide
# in toggle_locked_selected, passed to unlock
ui-drawing-edit-unlock = Unlock
# in toggle_locked_selected, passed to else
ui-drawing-edit-lock = Lock
# in outline_drop_row, passed to change
ui-drawing-edit-move-in-outliner = Move in Outliner
# in delete_selection, passed to say
ui-drawing-edit-lines-and-points-belong-to-the = These lines and points come from the model. Hide the view, or change the part.
# in delete_selection
ui-drawing-edit-a-drawing-keeps-at-least-one = A drawing needs at least one sheet. Add another before deleting this one.
# in delete_selection, passed to else
ui-drawing-edit-a-drawing-keeps-at-least-one-2 = A drawing needs at least one sheet
# in delete_selection, passed to else
ui-drawing-edit-delete-items = { $n ->
    [1] Delete
   *[other] Delete Items
}
# in toggle_hidden_lines, passed to on
ui-drawing-edit-show-hidden-lines = Show Hidden Lines
# in toggle_hidden_lines, passed to else
ui-drawing-edit-remove-hidden-lines = Remove Hidden Lines
# in toggle_tangent_edges, passed to change
ui-drawing-edit-tangent-edges = Tangent Edges
# in say_no_views, passed to say
ui-drawing-edit-there-are-no-views-yet-model = This drawing does not have any views yet. Add them with Model View or Standard 3 View.
# in break_alignment, passed to say
ui-drawing-edit-select-the-views-to-break-their = Select the views to break their alignment
# in break_alignment, passed to change
ui-drawing-edit-break-alignment = Break Alignment
# in standard_3_refusal, passed to unwrap_or_else
ui-drawing-edit-a-model = a model
# in standard_3_refusal, passed to Some
ui-drawing-edit-name-already-shows-shows-standard-3 = { $name } already shows { $shows }. Standard 3 View needs an empty sheet, so add a new one.
# in try_standard_3, passed to change
ui-drawing-edit-standard-3-view = Standard 3 View
# in add_sheet, passed to change
ui-drawing-edit-new-sheet = New Sheet
# in field_resolver, passed to number
ui-drawing-edit-the-measured-value = the measured value
# in commit_editing, passed to target
ui-drawing-edit-edit-note = Edit Note
# in commit_editing, passed to target
ui-drawing-edit-note-size = Note Size
# in commit_editing, passed to target
ui-drawing-edit-edit-dimension = Edit Dimension
# in commit_editing, passed to target
ui-drawing-edit-sheet-properties = Sheet Properties
# in commit_editing, passed to target
ui-drawing-edit-view-scale = View Scale
# in commit_editing, passed to target
ui-drawing-edit-turn-view = Turn View
# in commit_editing
ui-drawing-edit-edit-sheet-template = Edit Sheet Template
# in commit_editing, passed to target
ui-drawing-edit-edit-variable = Edit Variable
# in commit_editing, passed to target
ui-drawing-edit-model-property = Model Property
# in commit_editing, passed to target
ui-drawing-edit-edit-bill-of-materials = Edit Bill of Materials
# in commit_editing, passed to target
ui-drawing-edit-drawing-properties = Drawing Properties
# in commit_editing, passed to target
ui-drawing-edit-edit-style = Edit Style
# in commit_editing, passed to target
ui-drawing-edit-rename-style = Rename Style
# in commit_editing, passed to target
ui-drawing-edit-rename-folder = Rename Folder
# in commit_editing, passed to target
ui-drawing-edit-rename = Rename
# in preview, passed to ghost
ui-drawing-edit-flat-pattern = Flat Pattern
# in preview, passed to ghost
ui-drawing-edit-section-letter-letter = SECTION { $letter }-{ $letter }
# in preview, passed to detail_ghost
ui-drawing-edit-detail-next-letter = DETAIL { $next_letter }
# in steps
ui-drawing-edit-click-on-the-sheet-to-place = Click on the sheet to place the flat pattern
# in steps
ui-drawing-edit-click-one-corner-of-the-title = Click the first corner of the { LOWER($title) }'s box
# in steps
ui-drawing-edit-click-the-opposite-corner-it-snaps = Click the opposite corner. It snaps to the sheet's lines.
# in steps
ui-drawing-edit-model-label = Model: { $label }
# in steps
ui-drawing-edit-orientation-name = Orientation: { $name }
# in steps
ui-drawing-edit-click-on-the-sheet-to-place-2 = Click on the sheet to place it
# in steps
ui-drawing-edit-pick-the-part-to-draw = Select the part to draw
# in steps
ui-drawing-edit-from-n = From { $n }
# in steps
ui-drawing-edit-move-around-it-to-choose-click = Move the pointer around the view to choose, then click to place
# in steps
ui-drawing-edit-click-the-view-to-project-from = Select the view to project from
# in steps
ui-drawing-edit-cutting-n = Cutting { $n }
# in steps
ui-drawing-edit-start-of-the-cut-line = Start of the cut line
# in steps
ui-drawing-edit-click-where-the-cut-line-starts = Click where the cut line starts
# in steps
ui-drawing-edit-end-of-the-cut-line = End of the cut line
# in steps
ui-drawing-edit-click-where-it-ends-shift-straight = Click where the cut line ends · Hold Shift for a straight line
# in steps
ui-drawing-edit-click-to-place-section-l-l = Click to place SECTION { $l }-{ $l }
# in steps
ui-drawing-edit-click-the-centre-of-what-to = Click the centre of the area to enlarge
# in steps
ui-drawing-edit-centre = Centre
# in steps and in a tool's box: a circle's or an arc's centre picked, "Circle centre of Drawing View1"
ui-drawing-edit-circle-centre = Circle centre
# in steps
ui-drawing-edit-click-the-centre = Click the centre
# in steps
ui-drawing-edit-radius = Radius
# in steps
ui-drawing-edit-click-the-radius = Click the radius
# in steps
ui-drawing-edit-click-to-place-detail-next-letter = Click to place DETAIL { $next_letter }
# in steps, passed to at
ui-drawing-edit-extreme = Extreme
# in steps, passed to at
ui-drawing-edit-arc-end = Arc end
# in steps, passed to at
ui-drawing-edit-point = Point
# in steps, passed to kind
ui-drawing-edit-outline = Outline
# in steps, passed to curve
ui-drawing-edit-circle = Circle
# in steps, passed to curve
ui-drawing-edit-arc = Arc
# in steps, passed to curve
ui-drawing-edit-edge = Edge
# in steps
ui-drawing-edit-what-of-view = { $what } of { $view }
# in steps
ui-drawing-edit-click-to-place-or-another-edge = Click to place it, or select another edge to change what is measured
# in steps
ui-drawing-edit-click-an-edge-a-point-or = Select an edge, a point or a circle
# in steps
ui-drawing-edit-click-the-second-edge-or-point = Select the second edge or point
# in steps
ui-drawing-edit-click-an-edge-for-a-leader = Select an edge for a leader, or click empty space for a note without one
# in steps
ui-drawing-edit-leader = Leader
# in steps
ui-drawing-edit-click-where-the-text-goes-in = Click to place the text in the leader's view
# in steps, passed to else
ui-drawing-edit-click-where-the-text-goes-tab = Click to place the text · Tab switches between the view and the sheet
# in steps
ui-drawing-edit-click-what-it-points-at-or = Click what the leader should point at, or empty space for none
# in steps
ui-drawing-edit-click-what-the-new-leader-points = Click what the new leader should point at, or empty space
# in steps
ui-drawing-edit-click-circles-and-arcs = Click circles and arcs
# in steps
ui-drawing-edit-click-the-first-circle-or-edge = Select the first circle or edge
# in steps
ui-drawing-edit-first = First
# in steps
ui-drawing-edit-click-the-second = Select the second
# in steps
ui-drawing-edit-click-the-first-straight-edge = Select the first straight edge
# in steps
ui-drawing-edit-first-edge = First edge
# in steps
ui-drawing-edit-click-the-edge-it-meets-in = Select the edge it should meet, in the same view
# in steps
ui-drawing-edit-was-index = Was: { $index }
# in steps
ui-drawing-edit-ask-or-ok-for-the-one = { $ask }, or click OK to use the highlighted one ({ $at } of { $n })
# in steps
ui-drawing-edit-component = Component
# in steps
ui-drawing-edit-click-to-put-it-down = Click to place it
# in pick_labels
ui-drawing-edit-w-n-of-w2 = { $w } { $n } of { $w2 }
# in pick_labels, passed to else
ui-drawing-edit-w-of-w2 = { $w } of { $w2 }
# in tool_inputs, passed to ToolInput
ui-drawing-edit-its-box = The box
# in tool_inputs, passed to first
ui-drawing-edit-click-one-corner-of-the-title-2 = Click the first corner of the { LOWER($title) }'s box. It snaps to the sheet's lines.
# in tool_inputs, passed to first
ui-drawing-edit-click-the-opposite-corner = Click the opposite corner
# in tool_inputs, passed to ToolInput
ui-drawing-edit-project-from = Project from
# in tool_inputs, passed to ToolInput
ui-drawing-edit-none-yet = None yet
# in tool_inputs, passed to new
ui-drawing-edit-start = Start
# in tool_inputs, passed to new
ui-drawing-edit-end = End
# in tool_inputs, passed to ToolInput
ui-drawing-edit-view-to-cut = View to cut
# in tool_inputs, passed to ToolInput
ui-drawing-edit-cut-line = Cut line
# in tool_inputs, passed to ToolInput
ui-drawing-edit-its-two-ends-in-the-view = The two ends of the line, in the view
# in tool_inputs, passed to new
ui-drawing-edit-radius-show = Radius { $show }
# in tool_inputs, passed to ToolInput
ui-drawing-edit-view-to-enlarge = View to enlarge
# in tool_inputs, passed to ToolInput
ui-drawing-edit-its-centre-and-radius-in-the = The centre and radius, in the view
# in tool_inputs, passed to ToolInput
ui-drawing-edit-none = None
# in tool_inputs, passed to ToolInput
ui-drawing-edit-points-at = Points at
# in tool_inputs, passed to ToolInput
ui-drawing-edit-click-what-the-new-leader-points-2 = Click what the new leader should point at, or empty space
# in tool_inputs, passed to ToolInput
ui-drawing-edit-once-the-note-is-picked = Select the note first
# in tool_inputs, passed to ToolInput
ui-drawing-edit-circles-and-arcs = Circles and arcs
# in tool_inputs, passed to ToolInput
ui-drawing-edit-click-circles-and-arcs-each-gets = Click circles and arcs to add a centre mark to each
# in tool_inputs, passed to centreline
ui-drawing-edit-circles-or-edges = Circles or edges
# in tool_inputs, passed to else
ui-drawing-edit-straight-edges = Straight edges
# in tool_inputs, passed to unwrap_or_else
ui-drawing-edit-what-it-measured-2 = The geometry it measured
# in tool_inputs, passed to then
ui-drawing-edit-was-was-click-what-it-measures = This dimension measured { $was }. Select the geometry to measure now.
# in tool_inputs, passed to ToolInput
ui-drawing-edit-reference = Reference
# in tool_inputs, passed to ToolInput
ui-drawing-edit-click-a-components-edge-in-a = Select a component's edge in a view
# in placement_text, passed to p
ui-drawing-edit-in-view-moves-with-it = In { $view } · Moves with the view
# in placement_text, passed to unwrap_or
ui-drawing-edit-the-view = the view
# in placement_text, passed to p
ui-drawing-edit-on-sheet-stays-put = On { $sheet } · Does not move with a view
# in placement_text, passed to unwrap_or
ui-drawing-edit-the-sheet = the sheet
# in parse_tolerance
ui-drawing-edit-text-is-not-a-tolerance-write = { $text } is not a tolerance. Type one such as 0.1 or +0.1/-0.05.
# in apply_field_at, passed to Some
ui-drawing-edit-a-colour-is-rrggbb-like-c62828 = Type a colour as #rrggbb, such as #c62828
# in apply_field_at, passed to Some
ui-drawing-edit-a-height-is-more-than-nothing = The height must be more than 0
# in apply_field_at, passed to Some
ui-drawing-edit-t-is-not-a-value-type = { $t } is not a number. Type a number, or clear the field to use the model's value.
# in apply_field_at, passed to Some
ui-drawing-edit-text-is-not-a-scale-write = { $text } is not a scale. Type one such as 1:2, 2:1 or 0.5.
# in apply_field_at, passed to Some
ui-drawing-edit-write-the-size-as-width-height = Type the size as width × height in { $suffix }
# in apply_field_at, passed to Some
ui-drawing-edit-a-sheet-is-at-least-50 = A sheet must be at least 50 × { $show }
# in apply_field_at, passed to Some
ui-drawing-edit-text-is-not-a-scale-write-2 = { $text } is not a scale. Type one such as 1:2 or 2:1, or type sheet.
# in apply_field_at, passed to Some
ui-drawing-edit-text-is-not-an-angle-write = { $text } is not an angle. Type one such as 90 or 90°.
# in apply_field_at, passed to Err
ui-drawing-edit-t-is-not-a-text-height = { $t } is not a valid text height
# in apply_field_at, passed to Some
ui-drawing-edit-to-cannot-be-a-fields-name = { $to } is not a valid field name. Start with a letter, then use letters, digits or _.
# in apply_field_at, passed to Some
ui-drawing-edit-name-has-a-field-called-to = { $name } already has a field called { $to }
# in apply_field_at, passed to Some
ui-drawing-edit-this-sheet-has-no-field-name = The field { $name } is no longer on this sheet
# in apply_field_at, passed to Some
ui-drawing-edit-text-is-not-a-size-on = { $text } is not a valid size on the paper
# in apply_field_at, passed to Some
ui-drawing-edit-that-sheet-is-not-a-templates = That sheet does not belong to a template
# in apply_field_at, passed to Some
ui-drawing-edit-a-zone-is-10-mm-at = A zone must be at least 10 mm
# in apply_field_at, passed to Some
ui-drawing-edit-a-template-needs-a-title = Type a title for the template
# in apply_field_at, passed to Some
ui-drawing-edit-name-cannot-be-a-name-a = { $name } is not a valid name. Start with a letter, then use letters, digits or _.
# in apply_field_at, passed to Some
ui-drawing-edit-name-is-built-in-pick-another = { $name } is a built-in name. Choose another.
# in apply_field_at, passed to Some
ui-drawing-edit-there-is-already-a-variable-called = { $name } already exists
# in title, passed to self
ui-drawing-edit-re-attach = Re-attach
# in steps
ui-drawing-edit-in-n = In { $n }
# In the status bar: Split after (rows) of a bill of materials was given something else than a number
ui-drawing-edit-type-how-many-rows = Type the number of rows before the table splits, or leave this empty to never split it
# In the status bar: the first view put on a sheet was too big for it at the sheet's scale
ui-drawing-edit-the-sheet-is-scale-now = The sheet scale was changed to { $scale } so that the view fits
