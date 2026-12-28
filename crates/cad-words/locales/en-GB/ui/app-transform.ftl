### Text of crates/cad-ui/src/app_transform.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in duplicate, passed to ok_or
ui-app-transform-open-a-part-first = Open a part first
# in duplicate, passed to Err
ui-app-transform-duplicate-takes-bodies-with-curves-faces = Unable to duplicate faces together with bodies, curves or edges. Select one kind.
# in duplicate, passed to Err
ui-app-transform-edges-and-vertices-duplicate-as-curves = Edges and vertices can only be duplicated in Freeform
# in duplicate_curves, passed to ok_or
ui-app-transform-the-curves-are-not-open = The curves are not open for editing
# in duplicate_curves, passed to Err
ui-app-transform-the-models-edges-are-still-being = The model's edges are still loading. Try again.
# in duplicate_curves, passed to Err
ui-app-transform-element-has-no-curve-to-copy = { $element } could not be copied as a curve
# in duplicate_curves, passed to send_batch
ui-app-transform-duplicate-curves = Duplicate Curves
# in duplicate_curves
ui-app-transform-duplicate-edges = Duplicate Edges
# in duplicate_curves, passed to else
ui-app-transform-duplicate = Duplicate
# in transform, passed to Err
ui-app-transform-duplicate-copies-whole-bodies-select-faces = Duplicate only copies whole bodies. To copy this one, { $select }.
# in transform_refusal
ui-app-transform-its-faces-or-edges-or-the = its faces or edges, or the whole body ({ $k } selects bodies only)
# in transform_refusal, passed to bodies_key
ui-app-transform-its-faces-or-edges-or-the-2 = its faces or edges, or the whole body
# in transform_refusal
ui-app-transform-moving-a-bodys-point-is-not = Moving a body's vertex is not supported yet. Select { $select }.
# in repeat_tool, passed to ok_or
ui-app-transform-no-tool-has-run-in-this = No tool has been used in this part yet
# in repeat_tool, passed to ok_or
ui-app-transform-that-tool-is-not-there-any = That tool no longer exists
# in transform_frame_command
ui-app-transform-orientation-label = Orientation: { $label }
# in transform_frame_command
ui-app-transform-pivot-label = Pivot: { $label }
# in transform_frame_command, passed to say
ui-app-transform-click-where-the-pivot-goes-a = Click a point, a curve or a face to place the pivot
# in transform_frame_command, passed to Err
ui-app-transform-no-pivot-is-placed = Place a pivot first
# in bodies_frame_command, passed to scale
ui-app-transform-a-uniform-scale-goes-the-same = Turn off Uniform to scale each axis separately
# in bodies_frame_command, passed to else
ui-app-transform-only-translate-and-rotate-go-along = Only Translate and Rotate use an orientation
# in bodies_frame_command, passed to Err
ui-app-transform-normal-goes-square-to-a-face = Normal moves along a face's normal. Select a face.
# in bodies_frame_command, passed to Err
ui-app-transform-no-point-is-picked-to-scale = Select a point to scale about
# in bodies_frame_command, passed to Err
ui-app-transform-no-point-is-picked-to-turn = Select a point to rotate about
# in bodies_frame_command, passed to Err
ui-app-transform-only-rotate-turns-about-a-pivot = Only Rotate uses a pivot. Choose Rotate.
# in scale_apart, passed to ok_or
ui-app-transform-start-scale-first = Start Scale first
# in scale_apart, passed to Err
ui-app-transform-an-arc-or-a-circle-scales = An arc or a circle can only be scaled uniformly. Use S to scale it.
# in tool_box_active, passed to ok_or
ui-app-transform-start-a-feature-tool-first = Start a feature tool first
# in tool_box_active, passed to ok_or
ui-app-transform-that-tool-has-no-boxes = That tool does not have selection boxes
# in orient_normal, passed to say
ui-app-transform-orientation-normal = Orientation: Normal
# in curves_pivot_click, passed to say
ui-app-transform-pivot-placed-alt-v-takes-it = Pivot placed · Alt+V removes it
# in curves_move_command, passed to Err
ui-app-transform-an-arc-or-a-circle-scales-2 = An arc or a circle can only be scaled uniformly
# in curves_move_command, passed to Err
ui-app-transform-scale-takes-bodies-or-curves-one = Select bodies or curves to scale, not both
# in curves_move_begin
ui-app-transform-drag-an-arrow-a-square-or = Drag an arrow, a square or the centre, or type a distance · ↵ applies it
# in curves_move_begin, passed to how
ui-app-transform-drag-a-ring-or-type-an = Drag a ring, or type an angle · ↵ applies it
# in curves_move_begin, passed to how
ui-app-transform-drag-the-circle-or-type-a = Drag the circle, or type a scale · ↵ applies it
# in curves_move_read, passed to Err
ui-app-transform-fix-the-value-first = Fix the value first
# in curves_fit_command, passed to Err
ui-app-transform-curves-fit-degree-takes-a-degree = curves.fit_degree must be 3 or 5
# in curves_fit_begin, passed to Err
ui-app-transform-fit-curve-works-on-the-curves = Fit Curve only works in Freeform
# in curves_fit_begin, passed to say
ui-app-transform-type-a-tolerance-or-pick-a = Type a tolerance or choose a degree · ↵ or right-click applies it
# in curves_fit_accept, passed to Err
ui-app-transform-those-curves-make-no-curve-to = No curve could be fitted to those curves
# in transform, passed to bodies_key
ui-app-transform-select-the-body-whole-k-selects = select the whole body ({ $k } selects bodies only)
# in transform, passed to bodies_key
ui-app-transform-select-the-body-whole = select the body whole
