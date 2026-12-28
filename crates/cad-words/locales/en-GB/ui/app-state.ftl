### Text of crates/cad-ui/src/app_state.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

ui-app-state-finish-what-you-are-doing-first = Finish what you are doing first
ui-app-state-that-face-is-curved-select-a = That face is curved. Select a flat face.
ui-app-state-click-a-face-to-cross-the = Select a face or a body that crosses the sketch plane. Select bodies in the Outliner, or turn on Bodies in the selection filter. Press Enter to use every body.
# in needs_flat, passed to NOT_FLAT
ui-app-state-tool-needs-a-flat-face = { $tool } needs a flat face
# in foreign_not_editable, passed to String
ui-app-state-label-has-nothing-to-edit-its = { $label } does not have any settings to edit. You can add features to its bodies, or delete it.
# in title, passed to self
ui-app-state-line = Line
# in title, passed to self
ui-app-state-corner-rectangle = Corner Rectangle
# in title, passed to self
ui-app-state-centre-rectangle = Centre Rectangle
# in title, passed to self
ui-app-state-circle = Circle
# in title, passed to self
ui-app-state-3-point-arc = 3 Point Arc
# in title, passed to self
ui-app-state-centrepoint-arc = Centrepoint Arc
# in title, passed to self
ui-app-state-straight-slot = Straight Slot
# in title, passed to self
ui-app-state-polygon = Polygon
# in title, passed to self
ui-app-state-text = Text
# in title, passed to self
ui-app-state-spline = Spline
# in title, passed to self
ui-app-state-curve-control-point = Curve (Control Point)
# in title, passed to self
ui-app-state-point = Point
# in title, passed to self
ui-app-state-power-trim = Power Trim
# in title, passed to self
ui-app-state-corner-trim = Corner Trim
# in title, passed to self
ui-app-state-trim-away-inside = Trim Away Inside
# in title, passed to self
ui-app-state-trim-away-outside = Trim Away Outside
# in title, passed to self
ui-app-state-save-as-sketch-entity-template = Save as Sketch Entity Template…
# in title, passed to self
ui-app-state-insert-sketch-entity = Insert Sketch Entity
# in title, passed to self
ui-app-state-extend = Extend
# in title, passed to self
ui-app-state-sketch-fillet = Sketch Fillet
# in title, passed to self
ui-app-state-sketch-chamfer = Sketch Chamfer
# in title, passed to self
ui-app-state-offset-entities = Offset Entities
# in title, passed to self
ui-app-state-mirror-entities = Mirror Entities
# in title, passed to self
ui-app-state-move-entities = Move Entities
# in title, passed to self
ui-app-state-copy-entities = Copy Entities
# in title, passed to self
ui-app-state-rotate-entities = Rotate Entities
# in title, passed to self
ui-app-state-scale-entities = Scale Entities
# in title, passed to self
ui-app-state-linear-sketch-pattern = Linear Sketch Pattern
# in title, passed to self
ui-app-state-circular-sketch-pattern = Circular Sketch Pattern
# in title, passed to self
ui-app-state-insert-control-point = Insert Control Point
# in title, passed to self
ui-app-state-ellipse = Ellipse
# in title, passed to self
ui-app-state-partial-ellipse = Partial Ellipse
# in title, passed to self
ui-app-state-split-entities = Split Entities
# in title, passed to self
ui-app-state-bridge = Bridge
# in first_step, passed to self
ui-app-state-click-to-place-the-first-point = Click to place the first point
# in first_step, passed to self
ui-app-state-click-the-first-corner = Click the first corner
# in first_step, passed to self
ui-app-state-click-the-centre = Click the centre
# in first_step, passed to self
ui-app-state-click-the-start-point = Click the start point
# in first_step, passed to self
ui-app-state-click-the-first-centre = Click the first centre
# in first_step, passed to self
ui-app-state-type-the-text-then-click-where = Type the text, then click where it starts
# in first_step, passed to self
ui-app-state-click-the-first-point = Click the first point
# in first_step, passed to self
ui-app-state-click-the-first-control-point = Click the first control point
# in first_step, passed to self
ui-app-state-click-to-place-a-point = Click to place a point
# in first_step, passed to self
ui-app-state-click-a-curve-to-trim-it = Click a curve to trim it, or drag across curves
# in first_step, passed to self
ui-app-state-click-the-first-of-two-curves = Select the first of two curves to meet
# in first_step, passed to self
ui-app-state-click-the-first-bounding-curve = Select the first bounding curve
# in first_step, passed to self
ui-app-state-click-the-point-it-will-be = Select the template's insertion point
# in first_step, passed to self
ui-app-state-pick-a-template-in-the-pane = Select a template in the pane
# in first_step, passed to self
ui-app-state-point-at-the-end-to-extend = Point at the end of the curve to extend
# in first_step, passed to self
ui-app-state-click-a-corner = Select a corner
# in first_step, passed to self
ui-app-state-click-the-curves-to-offset = Select the curves to offset
# in first_step, passed to self
ui-app-state-click-what-to-mirror-then-the = Select what to mirror, then the line
# in first_step, passed to self
ui-app-state-click-the-base-point = Click the base point
# in first_step, passed to self
ui-app-state-click-the-centre-to-pattern-about = Select the centre to pattern about
# in first_step, passed to self
ui-app-state-click-the-control-polygon-or-the = Click the control polygon or the curve
# in first_step, passed to self
ui-app-state-click-a-curve-where-to-split = Click where to split the curve
# in first_step, passed to self
ui-app-state-click-where-the-bridge-starts-on = Click where the bridge starts
ui-app-state-select-a-plane-or-a-flat = Select a plane or a flat face
# in environment_arg, passed to ok_or_else
ui-app-state-no-environment-v = There is no environment { $v }
# in thin_option, passed to ok_or
ui-app-state-result-is-solid-thin-or-surface = result is solid, thin or surface
# in thin_option, passed to map_err
ui-app-state-thin-side-is-outside-inside-or = thin_side is outside, inside or mid_plane
# in extrude_option, passed to ok_or
ui-app-state-start-is-sketch-offset-or-plane = start is sketch, offset or plane
# in extrude_option, passed to ok_or
ui-app-state-not-an-end = not a valid end
ui-app-state-a-construction-curve-is-for-reference = That is a construction curve. Select a normal curve.
# in problem, passed to unwrap_or_else
ui-app-state-it-could-not-be-built = it could not be built
# in face_frame, passed to ok_or
ui-app-state-that-face-is-not-on-screen = That face is not visible
# in face_frame, passed to ok_or
ui-app-state-that-body-is-not-on-screen = That body is not visible
# in edge_frame, passed to ok_or
ui-app-state-that-edge-is-not-on-screen = That edge is not visible
# in edge_direction, passed to ok_or_else
ui-app-state-that-edge-is-not-straight = That edge is not straight
# in plane_looked_at, passed to map_or_else
ui-app-state-face = Face
# in plane_looked_at, passed to map_or_else
ui-app-state-b-face = { $b } Face
# an error's message
ui-app-state-start-the-kernel-job-thread-value = the engine's thread could not be started: { $value }
# an error's message
ui-app-state-unknown-theme-value = unknown theme `{ $value }`
# in tool_running
ui-app-state-solving-the-mate = Solving the mate
# in held_click, passed to say
ui-app-state-still-opening-label = Still opening { $label }…
# in held_click, passed to say
ui-app-state-still-rebuilding-label = Still rebuilding { $label }…
# in held_click, passed to say
ui-app-state-still-task = Still { $task }…
# in stop_task, passed to Err
ui-app-state-nothing-is-running = Nothing is running
# in stop_task, passed to say
ui-app-state-stopped-task = Stopped { $task }
# in stop_task, passed to say
ui-app-state-stopping-the-scripts-change = Stopping the script's change
# in stop_task, passed to say
ui-app-state-stopped-task-the-engine-starts-again = Stopped { $task }. The engine is restarting.
# in flush_sketch, passed to Failed
ui-app-state-the-curves = the Curves
# in flush_sketch, passed to template_refused
ui-app-state-file-is-in-your-templates-folder = { $file } is already in your templates folder. Use another name.
# in loading_step, passed to Some
ui-app-state-reading-path = Reading { $path }
# in apply_reply, passed to say
ui-app-state-ran-name-as-its-file-has = Ran { $name } as it is saved on disk
# in apply_reply, passed to ok_or_else
ui-app-state-its-sketch-is-closed = the sketch is closed
# in apply_reply, passed to say
ui-app-state-name-is-saved-its-curves-stay = { $name } was saved, but its curves could not be replaced with the template: { $why }
# The status bar in the tab a part's own template is edited in, nothing selected.
ui-app-state-edit-template-change-the-curves = Edit Template: change the curves, then click OK
# Under "Saved Bracket": the part keeps the template itself.
ui-app-state-in-this-part = In this part.
# The same, where its dimensions follow variables. $names: their names.
ui-app-state-in-this-part-each-copy = Saved in this part. Each copy has its own { $names }.
# in apply_reply
ui-app-state-in-your-templates-folder = In your templates folder.
# in apply_reply
ui-app-state-in-your-templates-folder-each-copy = Saved in your templates folder. Each copy has its own { $join }.
# in apply_reply, passed to toast
ui-app-state-saved-name = Saved { $name }
# in apply_reply, passed to say
ui-app-state-roll-back-failed-message = Roll back failed: { $message }
# in apply_reply, passed to Some
ui-app-state-the-sketch-changed-and-its-regions = The sketch changed and the selected regions no longer exist. Change a dimension to restore them, or select other regions.
# in apply_reply, passed to say
ui-app-state-could-not-read-the-model-under = The model under the sketch could not be read: { $message }
# in apply_reply, passed to say
ui-app-state-what-failed-message = { $what } failed: { $message }
# in new_part, passed to named
ui-app-state-creating-label = Creating { $label }
# in new_part, passed to Failed
ui-app-state-new-part = New Part
# in open_showcase, passed to Err
ui-app-state-the-showcase-part-needs-a-real = The showcase part needs the modelling engine. The test engine makes no solids.
# in open_showcase, passed to named
ui-app-state-building-the-showcase = Building the showcase
# in open_showcase, passed to Some
ui-app-state-the-e = The { $e }
# in open_showcase, passed to Failed
ui-app-state-open-showcase-part = Open Showcase Part
# in open_surface_showcase, passed to Err
ui-app-state-the-surface-showcase-needs-a-real = The surface showcase needs the modelling engine. The test engine makes no shapes.
# in open_surface_showcase, passed to named
ui-app-state-building-the-surface-showcase = Building the surface showcase
# in open_surface_showcase, passed to Failed
ui-app-state-open-surface-showcase = Open Surface Showcase
# in open_velarium_showcase
ui-app-state-the-velarium-showcase-needs-volastras-engine = The Velarium showcase needs { -app }'s own engine. The test engine makes no shapes.
# in open_velarium_showcase, passed to named
ui-app-state-building-the-velarium-showcase = Building the Velarium showcase
# in open_velarium_showcase, passed to Failed
ui-app-state-open-velarium-showcase = Open Velarium Showcase
# in roll_view_back, passed to Failed
ui-app-state-roll-back = Roll back
# in roll_view_back, passed to Failed
ui-app-state-the-part-before-it-could-not = the earlier state of the part could not be shown
# in load_base, passed to Failed
ui-app-state-show-the-edges-to-pick = Select edges that are visible
# in refresh_tree, passed to named
ui-app-state-undoing = Undoing
# in refresh_tree, passed to named
ui-app-state-redoing = Redoing
# in close_document, passed to Err
ui-app-state-that-document-is-not-open = That document is not open
# in close_document, passed to Failed
ui-app-state-close-label = Close { $label }
# in refresh_model, passed to say
ui-app-state-reading-sketches = Reading sketches
# in refresh_model, passed to say
ui-app-state-meshing-bodies = Meshing bodies
# in refresh_model, passed to say
ui-app-state-meshing-curves-and-surfaces = Meshing curves and surfaces
# in refresh_model, passed to say
ui-app-state-drawing = Drawing
# in refresh_model, passed to Failed
ui-app-state-show-the-model = Show the model
# in set_sketch_plane
ui-app-state-label-is-on-plane-now = { $label } is on { $plane } now
# in set_sketch_plane, passed to support
ui-app-state-label-is-on-that-face-now = { $label } is on that face now
# in set_sketch_plane, passed to named
ui-app-state-moving-label = Moving { $label }
# in set_sketch_plane, passed to Failed
ui-app-state-edit-sketch-plane = Edit Sketch Plane
# in begin_sketch, passed to say
ui-app-state-this-document-has-no-part-to = This document does not contain a part to sketch in
# in begin_sketch, passed to say
ui-app-state-that-plane-is-not-in-the = That plane is not in the part
# in open_sketch_in_kernel, passed to named
ui-app-state-opening-label = Opening { $label }
# in open_sketch_in_kernel, passed to transaction_begin
ui-app-state-new-sketch = New Sketch
# in edit_sketch, passed to transaction_begin
ui-app-state-edit-label = Edit { $label }
# in edit_sketch, passed to Failed
ui-app-state-edit-sketch = Edit Sketch
# in close_sketch_as, passed to Err
ui-app-state-the-sketch-is-still-being-created = The sketch is still being created. Try again in a moment.
# in close_sketch_as, passed to accept
ui-app-state-exit-sketch = Exit Sketch
# in close_sketch_as, passed to else
ui-app-state-discard = Discard
# in close_sketch_as
ui-app-state-rebuilding = Rebuilding
# in close_sketch_as
ui-app-state-closing-the-sketch = Closing the sketch
# in close_sketch_as
ui-app-state-discarding-the-sketch = Discarding the sketch
# in open_tool_group, passed to Err
ui-app-state-no-tool-group-name = There is no tool group { $name }
# in start_sketch, passed to say
ui-app-state-the-curves-are-still-coming-try = The curves are still loading. Try again in a moment.
# in pick_sketch_whole, passed to say
ui-app-state-label-is-made-after-this-sketch = { $label } comes after this sketch in the tree, so the sketch cannot use it
# in edit_feature, passed to Err
ui-app-state-label-came-from-a-file-read = { $label } cannot be edited, because its file was not stored. Delete it and import the file again.
# in edit_feature, passed to Err
ui-app-state-editing-features-needs-a-real-engine = Editing features needs the modelling engine. The test engine makes no solids.
# in edit_feature, passed to Err
ui-app-state-open-a-part-first = Open a part first
# in edit_feature, passed to Err
ui-app-state-that-feature-is-gone = That feature no longer exists
# in edit_feature
ui-app-state-the-standard-planes-have-nothing-to = The standard planes cannot be edited. Press { $k } to sketch on one.
# in edit_feature
ui-app-state-the-standard-planes-have-nothing-to-2 = The standard planes cannot be edited. Use New Sketch to sketch on one.
# in edit_feature, passed to Err
ui-app-state-label-is-rolled-back-drag-the = { $label } is rolled back. Drag the rollback bar below it first.
# in edit_feature, passed to Failed
ui-app-state-edit-the-feature = Edit the feature
# in rollback, passed to Err
ui-app-state-this-document-has-no-part = This document does not contain a part
# in rollback, passed to ok_or
ui-app-state-select-the-feature-or-sketch-to = Select the feature or sketch to roll back
# in rollback, passed to named
ui-app-state-rolling-back = Rolling back
# in measure_selection, passed to Failed
ui-app-state-measure-the-selection = Measure the selection
# in normal_to, passed to ok_or
ui-app-state-normal-to-needs-a-plane = Select a plane to use Normal To
# in normal_to, passed to Err
ui-app-state-normal-to-needs-something-flat-select = Normal To needs a plane, a sketch, a flat face or a cylindrical face
# in copies_bodies, passed to Err
ui-app-state-title-is-copying-features-click-bodies = { $title } is copying features. Click Bodies to copy whole bodies instead.
# in hint, passed to else
ui-app-state-starting = Starting…
# in hint, passed to pages
ui-app-state-make-a-part-an-assembly-or = Create a part, an assembly or a drawing
# in hint, passed to start_page
ui-app-state-make-a-part-an-assembly-or-2 = Create a part, an assembly or a drawing, or go back to a tab above
# in hint, passed to Some
ui-app-state-building-the-part-from-the-script = Building the part from the script
# in hint, passed to key_does
ui-app-state-stops-it = stops it
# in hint, passed to Some
ui-app-state-change-the-script-then-run-script = Change the script, then use Run Script
# in hint, passed to key_does
ui-app-state-runs-it = runs it
# in hint, passed to Some
ui-app-state-edit-sketch-plane-pick-where-sketch = Edit Sketch Plane: select a plane or a flat face for { $sketch }
# in hint, passed to Some
ui-app-state-new-sketch-pick-a-plane-or = New Sketch: select a plane or a flat face in the view or the tree
# in hint, passed to mode
ui-app-state-normal-to-plane = Normal To { $plane }
# in hint, passed to unwrap_or
ui-app-state-the-sketch-plane = the sketch plane
# in hint, passed to else
ui-app-state-n-model-items = { $n ->
    [one] { $n } model item
   *[other] { $n } model items
}
# in hint, passed to Some
ui-app-state-what-picked-project-brings-them-into = { $what } selected · Use Project to add them to the sketch
# in hint, passed to editor
ui-app-state-opening-label-2 = Opening { $label }…
# in hint
ui-app-state-result-name-drag-the-dot-or = { $result_name }: drag the dot or type a distance
# in hint, passed to kind
ui-app-state-result-name-click-surfaces-to-add = { $result_name }: select surfaces to add or remove · { $pick }
# in hint
ui-app-state-they-close-a-volume-a-solid = they enclose a volume, so the result is a solid
# in hint
ui-app-state-they-close-a-volume-solid-makes = they enclose a volume · Choose Solid to make a solid
# in hint
ui-app-state-open-where-red = Red edges are open
# in hint
ui-app-state-knitted-as-you-pick = Knitted while you select
# in hint, passed to kind
ui-app-state-result-name-click-to-add-or = { $result_name }: click to add or remove
# in hint
ui-app-state-n-relations = { $n ->
    [1] Relation
   *[other] { $n } relations
}
# in hint, passed to Some
ui-app-state-what-of-the-curves-selected = { $what } selected in Curves
# in hint
ui-app-state-curve = Curve
# in hint
ui-app-state-n-curves = { $n } curves
# in hint
ui-app-state-n-points = { $n } points
# in hint
ui-app-state-n-curves-and-points = { $n } curves and points
# in hint, passed to Some
ui-app-state-drag-to-move = drag to move
# in hint, passed to key_does
ui-app-state-dimensions-it = dimensions it
# in hint, passed to Some
ui-app-state-what-of-sketch-selected = { $what } of { $sketch } selected
# in hint, passed to key_does
ui-app-state-extrudes-the-sketch = extrudes the sketch
# in hint, passed to key_does
ui-app-state-edits-it = edits it
# in hint, passed to Some
ui-app-state-what-selected = { $what } selected
# in hint, passed to Some
ui-app-state-shift-click-adds = Shift-click adds
# in hint, passed to key_does
ui-app-state-extrudes-it = extrudes it
# in hint, passed to Some
ui-app-state-elements-selected = { $elements } selected
# in hint, passed to Some
ui-app-state-unwrap-or-selected = { $unwrap_or } selected
# in hint, passed to unwrap_or
ui-app-state-plane = Plane
# in hint, passed to key_does
ui-app-state-sketches-on-it = sketches on it
# in hint, passed to unwrap_or
ui-app-state-sketch = Sketch
# in hint, passed to Some
ui-app-state-label-selected = { $label } selected
# in hint
ui-app-state-freeform-click-a-body-or-a = Freeform: select a body or a face · Tools are not recorded in a timeline
# in hint
ui-app-state-click-a-plane-then-sketch-k = Select a plane, then Sketch ({ $k }). Or press { $k } first.
# in hint
ui-app-state-click-a-plane-then-sketch-or = Select a plane, then use Sketch, or use Sketch and then select the plane
# in pick_noun
ui-app-state-edge = Edge
# in pick_noun
ui-app-state-vertex = Vertex
# in pick_noun
ui-app-state-region = Region
# in pick_noun
ui-app-state-nothing = Nothing
# in pick_noun
ui-app-state-count-items = { $count } items
# in editor_hint, passed to fresh
ui-app-state-type-a-value-or-expression-applies = Type a value or expression · ↵ applies · Esc keeps the measured value
# in editor_hint, passed to else
ui-app-state-type-a-value-or-expression-applies-2 = Type a value or expression · ↵ applies · Esc cancels
# in editor_hint, passed to cmd
ui-app-state-relations-off-while-is-held = {" "}· no relations are added while ⌘ is held
# in editor_hint, passed to then
ui-app-state-automode-dimension-pick-a-line-an = Automode Dimension: select a line, an arc, a circle, two points, a point and a line, or two lines, in the sketch or the model
# in editor_hint
ui-app-state-click-empty-space-to-place-the = Click empty space to place the dimension, or select a second entity. Shift-click an arc or circle to measure to its rim.
# in editor_hint, passed to then
ui-app-state-title-pick-wants-then-more = { $title }: select { $wants }, then add more
# in editor_hint, passed to then
ui-app-state-when-done = when done
# in editor_hint, passed to then
ui-app-state-title-pick-wants = { $title }: select { $wants }
# in editor_hint, passed to then
ui-app-state-project-geometry-click-a-model-edge = Project Geometry: select a model edge or vertex, or select a face or body to project all its edges
# in editor_hint, passed to then
ui-app-state-intersection-curve-click-a-face-or = Intersection Curve: select a face, or a body in the Outliner or with Bodies on in the selection filter · ↵ uses every body
# in sketch_hint
ui-app-state-of-another-sketch = of another sketch
# in sketch_hint, passed to else
ui-app-state-of-the-model = of the model
# in sketch_hint, passed to Some
ui-app-state-count-whose-selected-project-brings-it = { $count } { $whose } selected · Use Project to add it to the sketch · Shift-click geometry in this sketch to add a relation or dimension
# in sketch_hint, passed to map
ui-app-state-k-clears = { $k } clears
# in sketch_hint, passed to plane
ui-app-state-label-normal-to-the-label2-what = { $label } · Looking square at the { $label2 }. Curves are drawn on it, and dimensions are measured on it · Hold ⌘ for no snaps or relations
# in sketch_hint, passed to plane
ui-app-state-label-what-is-drawn-lands-on = { $label } · Curves are drawn on the plane or face under the pointer · Hold ⌘ for no snaps or relations
# in sketch_hint, passed to Some
ui-app-state-drag-a-point-to-move-it = drag a point to move it, or select it to use the gizmo
# in sketch_hint, passed to template
ui-app-state-label-this-sketch-is-the-template = { $label }: this sketch is the template, and its origin is the insertion point
# in sketch_hint, passed to else
ui-app-state-label-on-plane = { $label } on { $plane }
# in sketch_hint, passed to unwrap_or
ui-app-state-its-plane = its plane
# in sketch_hint, passed to Some
ui-app-state-drag-geometry-to-move-it = drag geometry to move it
# in sketch_hint, passed to Some
ui-app-state-click-an-edge-of-the-model = click an edge of the model to dimension or project it
# in sketch_hint, passed to Some
ui-app-state-n-selected = { $n } selected
# in sketch_hint, passed to Some
ui-app-state-add-a-relation-from-the-bar = add a relation from the bar below
ui-app-state-volastra-hit-an-internal-error = { -app } had an internal error
# in execute
ui-app-state-that-command = That command
# in copy_value, passed to ok_or
ui-app-state-nothing-to-copy = Select something to copy
# in execute_inner, passed to Err
ui-app-state-unknown-command-id = unknown command { $id }
# in execute_inner, passed to Err
ui-app-state-the-script-is-running-wait-for = The script is running. Wait until it finishes, or press Stop.
# in execute_inner, passed to Err
ui-app-state-undo-inside-a-sketch-comes-with = To undo inside a sketch, use Undo while drawing. Discard reverts the whole sketch.
# in execute_inner, passed to Err
ui-app-state-nothing-to-redo = There is nothing to { $redo }
# in execute_inner, passed to Err
ui-app-state-select-a-face-or-a-body = Select a face or a body to zoom to
# in execute_inner, passed to ok_or
ui-app-state-which-matcap = No matcap was given
# in execute_inner, passed to ok_or
ui-app-state-start-a-feature-tool-first = Start a feature tool first
# in execute_inner, passed to ok_or
ui-app-state-which-feature = No feature was given
# in execute_inner, passed to Err
ui-app-state-name-built-fine = { $name } built fine
# in execute_inner, passed to Err
ui-app-state-there-is-no-object-named-name = There is no object called { $name }
# H pressed in a sketch with nothing selected that it hides
ui-app-state-in-a-sketch-select-then-press = Select another sketch in the tree to hide
# in execute_inner, passed to else
ui-app-state-select-a-body-plane-sketch-axis = Select something to hide
# in execute_inner, passed to show
ui-app-state-show = Show
# in execute_inner, passed to else
ui-app-state-hide = Hide
# in execute_inner, passed to keep_shown
ui-app-state-show-all = Show All
# in execute_inner, passed to ok_or
ui-app-state-select-a-feature-to-edit = Select a feature to edit
# in execute_inner, passed to Err
ui-app-state-edit-sketch-plane-needs-a-sketch = Select a sketch first, then use Edit Sketch Plane
# in execute_inner, passed to Err
ui-app-state-edit-sketch-needs-a-sketch-select = Select a sketch to edit first
# in execute_inner, passed to ok_or
ui-app-state-which-panel-part-evaluate-extension-or = The panel must be part, evaluate, extension or drawing
# in execute_inner, passed to say
ui-app-state-rebuilding-2 = Rebuilding…
# in execute_inner
ui-app-state-rebuilt = Rebuilt
# in execute_inner, passed to Failed
ui-app-state-rebuild = Rebuild
# in execute_inner, passed to ok_or
ui-app-state-selection-body-needs-a-body = selection.body needs a body
# in execute_inner, passed to Err
ui-app-state-no-tab-other-features-outliner-materials = There is no tab { $other }. Use features, outliner, materials or variables.
# in execute_inner, passed to on
ui-app-state-the-features-tree-scrolls-to-the = The Features tree scrolls to the feature you click in the view
# in execute_inner, passed to else
ui-app-state-the-features-tree-stays-where-you = The Features tree stays where you scrolled it
# in execute_inner, passed to ok_or
ui-app-state-tree-toggle-needs-an-object = tree.toggle needs an object
# in debug_language, passed to ok_or_else
ui-app-state-no-language-code-en-gb-accented = There is no language { $code }. Use en-GB, accented or ids.
# in debug_language, passed to say_status
ui-app-state-language-code = Language: { $code }
# in sketch_clipboard_command
ui-app-state-n-sketch-entities = { $n ->
    [one] { $n } sketch entity
   *[other] { $n } sketch entities
}
# in sketch_clipboard_command, passed to cut
ui-app-state-cut = Cut
# in sketch_clipboard_command, passed to else
ui-app-state-copied = Copied
# in sketch_clipboard_command, passed to paste_key
ui-app-state-verb-what-k-pastes-it-in = { $verb } { $what } · { $k } pastes { $n ->
    [one] it
   *[other] them
} in the same place, in this sketch or another
# in sketch_clipboard_command, passed to Ok
ui-app-state-pasted-what-in-place-selected-drag = { $what } pasted in the same place and selected. Drag to move.
# in sketch_clipboard_command, passed to Err
ui-app-state-nothing-copied-yet-select-curves-or = Nothing has been copied yet. Select curves or points and copy them first.
# in sketch_clipboard_command
ui-app-state-duplicated-what-in-place-selected-drag = { $what } duplicated in the same place and selected. Drag the copy to move it.
# in select_all_model, passed to n
ui-app-state-no-component-shows-show-all-brings = All components are hidden. Use Show All to show them.
# in select_all_model, passed to n
ui-app-state-n-components-selected = { $n ->
    [one] { $n } component selected
   *[other] { $n } components selected
}
# in select_all_model, passed to n
ui-app-state-no-body-shows-nothing-to-select = There are no visible bodies to select
# in select_all_model, passed to n
ui-app-state-n-bodies-selected = { $n ->
    [one] { $n } body selected
   *[other] { $n } bodies selected
}
# in sketch_command, passed to Err
ui-app-state-a-drawings-sketch-shows-its-details = While you edit a drawing's sketch, its details are shown next to the sheet
# in sketch_command, passed to Err
ui-app-state-open-a-sketch-first = Open a sketch first
# in sketch_command, passed to Err
ui-app-state-project-geometry-needs-a-real-engine = Project Geometry needs the modelling engine. The test engine makes no solids.
# in sketch_command, passed to Err
ui-app-state-intersection-curve-needs-a-real-engine = Intersection Curve needs the modelling engine. The test engine makes no solids.
# in start_extrude, passed to Err
ui-app-state-extrude-needs-a-real-engine-the = Extrude needs the modelling engine. The test engine makes no solids.
# in start_extrude, passed to Err
ui-app-state-this-document-has-no-body = This document does not contain a body
# in start_extrude, passed to needs_flat
ui-app-state-extrude = Extrude
# in start_extrude, passed to Err
ui-app-state-select-a-sketch-a-region-of = Select a sketch, a sketch region, a flat face or curves to extrude
# in start_extrude, passed to Err
ui-app-state-pick-regions-of-one-sketch-to = Select regions of one sketch to extrude together
# in start_fillet, passed to Err
ui-app-state-fillet-needs-a-real-engine-the = Fillet needs the modelling engine. The test engine makes no solids.
# in start_fillet
ui-app-state-fillet-rounds-edges-click-them = Select the edges to fillet
# in start_fillet, passed to else
ui-app-state-fillet-rounds-the-selected-edges-and = Fillet uses the selected edges and faces, and ignores the rest
# in start_fillet, passed to Err
ui-app-state-fillet-works-on-edges-and-faces = Fillet only works on edges and faces of one body
# in start_fillet, passed to Err
ui-app-state-there-is-no-solid-to-round = There is no solid to round yet
# in finish_feature, passed to say_status
ui-app-state-combine-left-n-bodies-what-it = Combine made { $n } separate bodies because the result is not connected
# in finish_feature, passed to say
ui-app-state-cancelled-the-curve-is-where-it = Cancelled. The curve was not changed.
# in flush_feature
ui-app-state-updating-unwrap-or-from-name = Updating { $unwrap_or } from { $name }
# in flush_feature, passed to unwrap_or
ui-app-state-import = Import
# in flush_feature, passed to named
ui-app-state-building-name = Building { $name }
# in flush_feature, passed to ApplyParams
ui-app-state-move-curves = Move Curves
# in flush_feature, passed to commit
ui-app-state-keep-the-feature = Keep the feature
# in flush_feature, passed to else
ui-app-state-cancel-the-feature = Cancel the feature
# in feature_option_set, passed to map_err
ui-app-state-contact-is-contact-tangent-or-curvature = Contact must be contact, tangent or curvature
# in open_operation_menu
ui-app-state-add = Add
# in contract_click, passed to element
ui-app-state-a-body = a body
# in contract_click, passed to element
ui-app-state-a-face = a face
# in contract_click, passed to element
ui-app-state-an-edge = an edge
# in contract_click, passed to element
ui-app-state-a-feature = a feature
# in contract_click, passed to made
ui-app-state-the-result-name-made-that-click = That was made by this { $result_name }. Select { $what } that existed before it.
# in contract_click, passed to Some
ui-app-state-that-is-in-label-already-take = That is already selected in { $label }. Remove it there first.
# in contract_click, passed to Some
ui-app-state-they-go-on-one-face-click = All the holes must be on one face. Click the same face as the others.
# in debug_tool_state, passed to ok_or
ui-app-state-this-tool-has-no-boxes-to = This tool does not have selection boxes
# in debug_tool_state, passed to Refused
ui-app-state-it-could-not-be-used-here = This could not be used here. Rebuild to see why.
# in debug_tool_state, passed to Err
ui-app-state-debug-tool-state-no-state-other = debug.tool_state: no state { $other }
# in contract_command, passed to ok_or
ui-app-state-which-box = No selection box was given
# in contract_command, passed to ok_or
ui-app-state-which-entry = No item was given
# in contract_command, passed to ok_or
ui-app-state-which-choice = No option was given
# in contract_command, passed to ok_or
ui-app-state-one-curve-or-two = One curve or two?
# in contract_command, passed to ok_or
ui-app-state-from-where = No start point was given
# in contract_command, passed to ok_or
ui-app-state-to-where = No end point was given
# in contract_command, passed to Err
ui-app-state-that-box-keeps-the-order-its = The items in that box cannot be reordered
# in tool_part, passed to Err
ui-app-state-surfaces-need-a-real-engine-the = Surfaces need the modelling engine. The test engine makes no surfaces.
# in start_loft, passed to Err
ui-app-state-loft-takes-sketches-their-regions-and = Select sketches, sketch regions or faces to loft
# in start_edges_tool, passed to Err
ui-app-state-title-takes-edges-and-sketches-select = Select only edges and sketches for { $title }
# in start_knit, passed to Err
ui-app-state-knit-takes-surfaces-select-faces-of = Select a face of each surface to knit
# in start_plane, passed to Err
ui-app-state-a-plane-takes-three-references-at = A plane can have three references at most
# in sketch_click_inner, passed to say
ui-app-state-click-a-model-edge-vertex-or = Select a model edge, vertex or face to project
# in project_prompt: Project Geometry waiting with the selection filter on Faces (and not Points or Edges), after a click on no face, passed to say
ui-app-state-select-a-face-to-project-its-edges = Select a face to project its edges
# in project_prompt: the same with Bodies alone in the filter, after a click on no body
ui-app-state-select-a-body-to-project-its-edges = Select a body to project its edges
# in project_prompt: the same with Points or Edges and neither Faces nor Bodies, after a click on neither, a face among them
ui-app-state-select-a-model-edge-or-vertex-to = Select a model edge or vertex to project. To project faces, turn on Faces in the selection filter.
# in say_panicked, passed to unwrap_or
ui-app-state-no-message = (no message)
# in say_panicked, passed to Some
ui-app-state-title-did-not-finish-save-your = { $title } did not finish. Save your work and restart { -app }, because it may not work properly until you do. You can carry on if you need to.
# in say_panicked
ui-app-state-save = Save
# in say_panicked
ui-app-state-show-log = Show Log
# in say_crashed
ui-app-state-that-was-at-time-on-day = That happened at { $time } on { $day }. The log has the details.
# in say_crashed
ui-app-state-the-log-says-what-happened = The log has the details.
# in say_crashed
ui-app-state-volastra-stopped-unexpectedly-last-time = { -app } stopped unexpectedly last time
# in run, passed to say
ui-app-state-unknown-command-id-2 = Unknown command { $id }
# in editor_command, passed to Err
ui-app-state-sketch-select-held-takes-the-references = sketch.select_held needs the reference's geo
# in editor_command, passed to map_err
ui-app-state-bad-sketch-select-items-err = bad sketch.select items: { $err }
# in editor_command, passed to Err
ui-app-state-select-a-curve-of-the-chain = Select a curve in the chain first
# in editor_command, passed to Err
ui-app-state-sketch-tool-option-takes-a-name = sketch.tool_option needs a name and a value
# in editor_command, passed to Err
ui-app-state-sketch-type-field-takes-the-fields = sketch.type_field needs the field's index, or words
# in editor_command, passed to Err
ui-app-state-sketch-edit-pattern-takes-the-patterns = sketch.edit_pattern needs the pattern's step or a tie of it
# in editor_command, passed to Err: Edit Bridge with no bridge selected
ui-app-state-select-a-bridge-to-edit = Select a bridge to edit. A bridge is a control point curve with both ends on curves or edges.
# in editor_command, passed to Err
ui-app-state-debug-sketch-state-takes-the-path = debug.sketch_state needs the path to write to
# in editor_command, passed to Err
ui-app-state-debug-sketch-apply-takes-sketch-ops = debug.sketch_apply needs sketch ops: { $err }
# in editor_command, passed to Err
ui-app-state-debug-edit-dimension-takes-the-dimensions = debug.edit_dimension needs the dimension's id
# in editor_command, passed to Err
ui-app-state-sketch-trim-mode-takes-power-corner = sketch.trim_mode accepts power, corner, inside or outside
# in editor_command, passed to Err
ui-app-state-id-takes-a-value-from-0 = { $id } must be from 0 to 1
# in editor_command, passed to Err
ui-app-state-sketch-curve-degree-takes-a-degree = sketch.curve_degree needs a degree
# in editor_command, passed to Err
ui-app-state-diameter-radius-takes-radius-or-diameter = Diameter/Radius must be radius or diameter
# in editor_command, passed to Err
ui-app-state-arc-condition-takes-centre-or-min = Arc Condition must be centre or min
# in hint, passed to key_does
ui-app-state-cancels = cancels
# in hint, passed to key_does
ui-app-state-clears = clears
# in hint, passed to key_does
ui-app-state-deletes = deletes
# in hint, passed to key_does
ui-app-state-extrudes = extrudes
# in hint, passed to key_does
ui-app-state-fillets = fillets
# in editor_hint, passed to then
ui-app-state-ends = ends
# in sketch_hint, passed to key_does
ui-app-state-line-2 = line
# in sketch_hint, passed to key_does
ui-app-state-dimension = dimension
# in sketch_hint, passed to key_does
ui-app-state-rectangle = rectangle
# in sketch_hint, passed to key_does
ui-app-state-copies = copies
# What Copy or Cut in a sketch did, where Paste has no key: "Copied 2 sketch entities". $verb: Copied or Cut; $what: n-sketch-entities
ui-app-state-verb-what = { $verb } { $what }
# What several picked elements of one kind are called: "2 faces". $n: how many
ui-app-state-n-faces = { $n ->
    [one] { $n } face
   *[other] { $n } faces
}
# As n-faces: "2 edges"
ui-app-state-n-edges = { $n ->
    [one] { $n } edge
   *[other] { $n } edges
}
# As n-faces: "2 vertices"
ui-app-state-n-vertices = { $n ->
    [one] { $n } vertex
   *[other] { $n } vertices
}
# As n-faces: "2 regions", of a sketch
ui-app-state-n-regions = { $n ->
    [one] { $n } region
   *[other] { $n } regions
}
# Under "Saved Bracket": the template is in Imbrex. $n: its version there.
ui-app-state-in-imbrex-version = In { -pdm }, version { $n }.
