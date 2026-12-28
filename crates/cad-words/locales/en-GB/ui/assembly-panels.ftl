### Text of crates/cad-ui/src/assembly_panels.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in pattern_row, passed to map
ui-assembly-panels-pick-a-direction = Select a direction
# in parts, passed to map
ui-assembly-panels-by-s = by { $s }
# in bodies, passed to many
ui-assembly-panels-face-i-of-label = Face { $i } of { $label }
# in bodies, passed to else
ui-assembly-panels-face-of-label = Face of { $label }
# in bodies, passed to lost
ui-assembly-panels-face-lost = Face lost
# in bodies, passed to else
ui-assembly-panels-face = Face
# in rows, passed to Some
ui-assembly-panels-missing-body = Missing: { $body }
# in rows
ui-assembly-panels-missing-configuration = Missing configuration
# in rows, passed to else
ui-assembly-panels-missing-name = Missing: { $name }
# in rows, passed to mates_folder_row
ui-assembly-panels-mates-in-label = Mates in { $label }
# in rows, passed to mates_folder_row
ui-assembly-panels-mates = Mates
# in left_pane, passed to new
ui-assembly-panels-assembly = Assembly
# in left_pane, passed to new
ui-assembly-panels-variables = Variables
# in tree
ui-assembly-panels-errors = Errors
# in tree
ui-assembly-panels-over-defined = Over Defined
# in tree
ui-assembly-panels-not-solved = Not Solved
# in tree, passed to small_button
ui-assembly-panels-insert-components = Insert Components
# in row_element: the tooltip of a component that is one body of its part; $label: the row's name, $part: the part's
ui-assembly-panels-label-is-one-body-of-part = { $label }: one body of { $part }
# in state_tag, passed to AnyElement
ui-assembly-panels-shows-its-parts-display-state-name = Shows the display state { $name }. Choose another under Display State › in the right-click menu.
# in see_through_tag, passed to AnyElement
ui-assembly-panels-clicks-in-the-view-go-through = Clicks in the view pass through this component to what is behind it. Right-click this row and choose Make Opaque to make it selectable again.
# in see_through_tag, passed to child
ui-assembly-panels-transparent = Transparent
# the tooltip of the mark on a flexible sub-assembly's row; the others are rigid
ui-assembly-panels-this-sub-assembly-is-flexible = This sub-assembly is flexible. The parts inside it can move in this assembly.
# in fast_mark, passed to AnyElement
ui-assembly-panels-mesh-quality-is-fast-drawn-with = Mesh Quality is set to Fast, so this is drawn with fewer triangles. Change it under Mesh Quality in the right-click menu.
# in configuration_pill, passed to missing
ui-assembly-panels-its-part-no-longer-has-the = This component's configuration no longer exists in its part, so the default is used. Click to choose another.
# in configuration_pill, passed to else
ui-assembly-panels-uses-its-parts-configuration-name-a = Uses the configuration { $name }. Click to choose another.
# in arguments_pill
ui-assembly-panels-why-it-shows-as-it-last = { $why }. It is shown as it was last built. Click to open its arguments.
# in arguments_pill
ui-assembly-panels-part-number-label-a-click-opens = Part number { $label }. Click to open its arguments.
# in finish_ring, passed to AnyElement
ui-assembly-panels-unwrap-or-set-here-over-its = { $unwrap_or } is set here and replaces the part's own finish. Change it under Finish › in the right-click menu.
# in finish_ring, passed to unwrap_or
ui-assembly-panels-raw = Raw
# in row_element, passed to hidden
ui-assembly-panels-show = Show
# in row_element, passed to else
ui-assembly-panels-hide = Hide
# in row_element, passed to locate_button
ui-assembly-panels-locate = Locate…
# in row_element, passed to locate_button
ui-assembly-panels-the-parts-file-was-not-found = The part's file could not be found. Use Locate to draw this component and apply its mates.
# in row_element, passed to child
ui-assembly-panels-right-click-to-re-attach = right-click to Re-attach
# in row_element, passed to row_toggle
ui-assembly-panels-remove-face-finish = Remove Face Finish
# in pick_name, passed to String
ui-assembly-panels-what-of-comp = { $what } of { $comp }
# in pick_name, an entity on something inside a sub-assembly, or on one body of
# a part ("Face of Rotunda<1> in the PDM<1>")
ui-assembly-panels-what-of-inside-in-comp = { $what } of { $inside } in { $comp }
# in mate_panel, passed to unwrap_or_else
ui-assembly-panels-mate = Mate
# in mate_panel, passed to running_note
ui-assembly-panels-solving = Solving
# in mate_panel, passed to empty
ui-assembly-panels-pick-a-face-edge-vertex-or = Select a face, edge, vertex or plane of one component, or a component in the tree
# in mate_panel, passed to empty
ui-assembly-panels-none-yet = None yet
# in mate_panel, passed to lost_because
ui-assembly-panels-gone-from-its-part-or-not = The mated geometry was deleted from its part or cannot be used. Select a face, edge or vertex to replace it.
# in mate_panel, passed to waiting_row
ui-assembly-panels-pick-another-to-take-the-missing = Select another entity to replace the missing one
# in mate_panel, passed to waiting_row
ui-assembly-panels-pick-another-to-replace-one = Select another entity to replace a selected one
# in mate_panel, passed to waiting_row
ui-assembly-panels-then-one-of-another-component = Then select one on another component
# in mate_panel, passed to tool_section
ui-assembly-panels-entities-to-mate = Entities to mate
# in mate_panel, passed to tool_section
ui-assembly-panels-standard-mates = Standard mates
# in mate_panel
ui-assembly-panels-type-a-value = Type a value
# in mate_panel, passed to tool_section
ui-assembly-panels-side = Side
# in mate_panel
ui-assembly-panels-flip = Flip
# in mate_panel, what the number keys do while a mate with no value of its own is chosen
ui-assembly-panels-type-a-distance = Type a distance
# in mate_panel, passed to tool_section
ui-assembly-panels-alignment = Alignment
# in mate_panel, passed to new
ui-assembly-panels-aligned = Aligned
# in mate_panel
ui-assembly-panels-aligned-anti-aligned = Aligned / Anti-Aligned
# in mate_panel, passed to tool_section
ui-assembly-panels-axes = Axes
# in mate_panel, passed to switch_row
ui-assembly-panels-align-axes = Align axes
# in mate_panel, passed to Some
ui-assembly-panels-each-parts-x-y-and-z = The X, Y and Z axes of both parts point the same way
# in pattern_panel, passed to running_note
ui-assembly-panels-building = Building
# in pattern_panel, passed to button
ui-assembly-panels-show-variable = Show Variable
# in pattern_panel, passed to button
ui-assembly-panels-unlink = Unlink
# in pattern_panel
ui-assembly-panels-total-angle = Total angle
# in pattern_panel, passed to Some
ui-assembly-panels-the-instances-spread-over-the-total = Spreads the instances over the total angle
# in pattern_panel, passed to tool_section
ui-assembly-panels-instances = Instances
# in pattern_panel, passed to empty
ui-assembly-panels-none = None
# in pattern_panel, passed to new
ui-assembly-panels-instance-i = Instance { $i }
# in pattern_panel, a row of Instances to Skip where the pattern has a Direction 2: which instance along Direction 1, and which row along Direction 2, each counted from 1
ui-assembly-panels-instance-i-of-row = Instance { $i }, row { $row }
# in pattern_panel
ui-assembly-panels-next-box = Next box
# in pattern_panel, passed to Some
ui-assembly-panels-tab = Tab
# in flip_row, passed to child
ui-assembly-panels-touches-the-face-on-one-side = Touches one side of the face
# in refused_card, passed to button
ui-assembly-panels-vary-by-configuration = Vary by Configuration
# in transform_panel
ui-assembly-panels-move-component = Move Component
# in transform_panel
ui-assembly-panels-rotate-component = Rotate Component
# in transform_panel
ui-assembly-panels-drag-an-arrow-a-square-or = Drag an arrow, a square or the centre. Its mates still apply.
# in transform_panel
ui-assembly-panels-drag-a-ring-to-turn-it = Drag a ring to rotate it. Its mates still apply.
# in transform_panel
ui-assembly-panels-drag-an-arrow-a-square-or-2 = Drag an arrow, a square or the centre to move { $n }. Their mates apply when you release.
# in transform_panel
ui-assembly-panels-drag-a-ring-to-turn-n = Drag a ring to rotate { $n } about their centre. Their mates apply when you release.
# in transform_panel
ui-assembly-panels-select-floating-components = Select floating components
# in all_of: two components, inside "Drag an arrow … to move { $n }. Their mates apply when you let go."
ui-assembly-panels-both = both
# in all_of, passed to n
ui-assembly-panels-all-n = all { $n }
# in insert_panel, passed to nothing_open
ui-assembly-panels-nothing-open-to-bring-in-open = There is no open part or assembly to insert. Open one, or browse for a file.
# in insert_panel, passed to then_some
ui-assembly-panels-save-it-first = save it first
# in insert_panel
ui-assembly-panels-from-imbrex = From { -pdm }
# in insert_panel, passed to tool_section
ui-assembly-panels-open-parts-and-assemblies = Open parts and assemblies
# in insert_panel, passed to tool_section
ui-assembly-panels-from-a-file = From a file
# in insert_panel
ui-assembly-panels-put-it-down = Place it
# in insert_panel, passed to Some
ui-assembly-panels-click = Click
# the tray's hint while Insert Components is open and nothing is being
# placed: beside it, Click
ui-assembly-panels-choose-one-from-the-list = Choose one from the list
# in split_section, passed to switch_row
ui-assembly-panels-split-parts = Split parts
# in split_section, passed to Some
ui-assembly-panels-each-body-ticked-goes-in-as = Each ticked body becomes a separate part
# in split_section, passed to child
ui-assembly-panels-one-component-display-name-as-the = The whole part as one component, { $display_name }
# in split_section, passed to tool_section
ui-assembly-panels-bodies = Bodies
# in paste_panel, passed to tool_section
ui-assembly-panels-copies-of = Copies of
# in paste_panel, passed to else
ui-assembly-panels-put-them-down = { $n ->
    [1] Place it
   *[other] Place them
}
# in paste_panel, passed to then
ui-assembly-panels-the-copies-are-on-their-way = Creating the copies…
# in split_panel, passed to tool_card
ui-assembly-panels-split-display-name = Split { $display_name }
# in split_panel, passed to child
ui-assembly-panels-reading-the-parts-bodies = Reading the part's bodies…
# in split_panel, passed to Some
ui-assembly-panels-still-reading-the-parts-bodies = Loading the part's bodies…
# in split_panel, passed to child
ui-assembly-panels-label-in-name-the-configuration-it = { $label } in its current configuration, { $name }
# in split_panel, passed to tool_section
ui-assembly-panels-bodies-to-keep = Bodies to keep
# in split_panel
ui-assembly-panels-moves-to-b = moves to { $b }
# in split_panel
ui-assembly-panels-on-b-attach-again = on { $b }: attach again
# in split_panel
ui-assembly-panels-goes-to-clone = moves to { $clone }
# in split_panel
ui-assembly-panels-a-split-part-cannot-be-put = Splitting a part can only be reversed with Undo.
# in split_panel
ui-assembly-panels-one-leaves-the-assembly-a-split = { $one } will leave the assembly. Splitting a part can only be reversed with Undo.
# in split_panel
ui-assembly-panels-many-leave-the-assembly-a-split = { $many } will leave the assembly. Splitting a part can only be reversed with Undo.
# in split_panel, where many are not ticked: $n, how many
ui-assembly-panels-count-leave-the-assembly-a-split = { $n } bodies will leave the assembly. Splitting a part can only be reversed with Undo.
# in split_panel: the row over the bodies, its box ticking all of them or none
ui-assembly-panels-all-bodies = All
# in split_panel: why OK waits, no body ticked
ui-assembly-panels-tick-a-body-to-keep = Tick at least one body
# in isolate_pill, passed to child
ui-assembly-panels-n-component-else-showing = { $n } { $n ->
    [one] component
   *[other] components
} showing
# in isolate_pill, passed to small_button
ui-assembly-panels-exit-isolate = Exit Isolate
# in mate_panel, passed to new
ui-assembly-panels-anti-aligned = Anti-Aligned
# A component's row's note: its part's file is not found
ui-assembly-panels-missing-tag = missing
# A component's or a mate's row's note: suppressed in the configuration showing
ui-assembly-panels-suppressed-tag = suppressed
# in split_card: the heading of the bodies' list, where the part keeps pieces of its own
ui-assembly-panels-bodies-to-split-off = Bodies to split off
# in split_card: where a mate goes, a mate on a piece that stays in the component; $name is the component's
ui-assembly-panels-stays-on-name = stays on { $name }
# in split_panel: the bodies left as part of the part; $names: and_list_text, $count how many, $component the component they stay in
ui-assembly-panels-names-are-part-of-part = { $count ->
    [one] { $names } is part of { $part } and will stay in { $component }.
   *[other] { $names } are part of { $part } and will stay in { $component }.
}
# in value_row, passed to switch_row: a Distance or an Angle that moves between two ends
ui-assembly-panels-limits = Limits
# in value_row, the tip of Limits
ui-assembly-panels-moves-between-a-minimum-and-a = Lets the distance or angle change between a minimum and a maximum
# in value_row: the least a limited Distance or Angle may be
ui-assembly-panels-minimum = Minimum
# in value_row: the most a limited Distance or Angle may be
ui-assembly-panels-maximum = Maximum
# in value_field_row, in the field of a Minimum or a Maximum that is not set
ui-assembly-panels-no-limit = None
