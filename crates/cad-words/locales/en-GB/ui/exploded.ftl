### Text of crates/cad-ui/src/exploded.rs and exploded_view.rs: an
### assembly's exploded views, their tool, their panel in the docks and the pill over the view.

# the tool's name, its panel's title and the undo step that makes one
ui-exploded-exploded-view = Exploded View
# the start of a new one's name: Exploded View1
ui-exploded-exploded-view-stem = Exploded View
# the last row of the Exploded Views panel
ui-exploded-new-exploded-view = New Exploded View
# its first row: the assembly together
ui-exploded-assembled = Assembled
# beside each: $n how many steps
ui-exploded-n-steps = { $n ->
    [one] 1 step
   *[other] { $n } steps
}
# a row's menu, and the undo steps
ui-exploded-edit-exploded-view = Edit Exploded View
ui-exploded-rename = Rename
ui-exploded-duplicate = Duplicate
ui-exploded-collapse = Collapse
ui-exploded-delete = Delete
ui-exploded-rename-exploded-view = Rename Exploded View
ui-exploded-duplicate-exploded-view = Duplicate Exploded View
ui-exploded-delete-exploded-view = Delete Exploded View
# a step's menu in the tool
ui-exploded-suppress = Suppress
ui-exploded-unsuppress = Unsuppress
# the pill over the view: $name the exploded view's name
ui-exploded-exploded-name = Exploded: { $name }
# the slider's tooltip, on the pill
ui-exploded-slider-tip = Drag to bring the assembly together
# the status bar while one shows
ui-exploded-drag-the-slider = Drag the slider to bring the assembly together
# the tool's headings and fields
ui-exploded-name = Name
ui-exploded-components = Components
ui-exploded-direction = Direction
ui-exploded-distance = Distance
ui-exploded-steps = Steps
ui-exploded-explode-lines = Explode lines
ui-exploded-explode-lines-tip = Draws a line from each component's normal position to where it is shown
ui-exploded-reverse-direction = Reverse Direction
# the boxes while empty, and what they say when clicks go elsewhere
ui-exploded-select-components-to-move = Select components to move
ui-exploded-select-a-direction = Select a face, an edge, a plane or an axis for the direction
ui-exploded-none-yet = None yet
# the list of steps, empty
ui-exploded-no-steps-yet = None yet
# the button that works the steps out, and its tooltips
ui-exploded-auto-explode = Auto Explode
ui-exploded-auto-explode-tip = Create the steps for the whole assembly
ui-exploded-auto-explode-replaces = Create the steps for the whole assembly again. This replaces the current steps.
# a step's row
ui-exploded-suppressed = Suppressed
ui-exploded-lost = Lost
# a component of a step that is deleted: $name its name
ui-exploded-missing = Missing: { $name }
# the status bar while the tool is open; $name a deleted component's name
ui-exploded-click-a-component = Click a component to move
ui-exploded-drag-the-arrow = Drag the arrow, or click more components to move with it
ui-exploded-click-the-next = Click the next component to move
ui-exploded-was-deleted-select-another = { $name } was deleted. Select a component to replace it.
# why OK waits
ui-exploded-select-a-component = Select a component to move, or use Auto Explode
# refusals
ui-exploded-drag-the-arrow-first = Drag the arrow to move the component first
ui-exploded-nothing-to-explode = There is nothing to explode. At least two components must be visible.
ui-exploded-not-a-component = Click a component of this assembly
ui-exploded-no-such-view = Select an exploded view first
ui-exploded-open-an-assembly-first = Open an assembly first
ui-exploded-name-is-taken = There is already an exploded view called { $name }
# a component dragged while the assembly is shown apart
ui-exploded-collapse-to-move = Collapse the exploded view to move components
# why Collapse is grey
ui-exploded-assembled-already = There is no exploded view open
