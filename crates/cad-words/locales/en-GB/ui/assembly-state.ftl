### Text of crates/cad-ui/src/assembly_state.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

ui-assembly-state-an-assembly-cannot-go-inside-itself = An assembly cannot contain itself
ui-assembly-state-select-a-copy-a-component-pattern = Select a copy made by a component pattern to skip it
# in isolated_text, passed to levels
ui-assembly-state-isolated = Isolated
# in isolated_text, passed to levels
ui-assembly-state-isolated-n-levels = Isolated, { $n } levels
# in assembly_doc, passed to ok_or_else
ui-assembly-state-open-an-assembly-first = Open an assembly first
# in assembly_inner, passed to ok_or
ui-assembly-state-which-body = No body was given
# in assembly_inner, passed to Err
ui-assembly-state-insert-from-a-file-needs-a = Insert from a file needs its path: {"{"}"path": "…"{"}"}
# in assembly_inner, passed to ok_or
ui-assembly-state-which-component = No component was given
# in assembly_inner, passed to ok_or
ui-assembly-state-which-part-or-body-in-it = Choose a part or a body inside this component
# in assembly_inner, passed to ok_or
ui-assembly-state-that-component-is-gone = That component no longer exists
# in assembly_inner, passed to ok_or
ui-assembly-state-which-mate = No mate was given
# in assembly_inner, passed to ok_or
ui-assembly-state-normal-or-fast = Normal or Fast?
# in assembly_inner, passed to Err
ui-assembly-state-select-the-components-first = Select the components first
# in assembly_inner, passed to ok_or
ui-assembly-state-pick-a-pattern-to-edit = Select a pattern to edit
# in assembly_inner, passed to ok_or
ui-assembly-state-the-pattern-tool-is-not-open = The pattern tool is not open
# in assembly_inner, passed to ok_or
ui-assembly-state-pick-a-mate-to-edit = Select a mate to edit
# in assembly_inner, passed to Err
ui-assembly-state-select-mates-in-the-mates-folder = Select mates in the Mates folder to suppress them
# in assembly_inner, passed to assembly_job
ui-assembly-state-suppress = Suppress
# in assembly_inner, passed to assembly_job
ui-assembly-state-suppressing = Suppressing
# in assembly_inner, passed to inside
ui-assembly-state-only-the-assemblys-own-components-are = Only the assembly's own components can be suppressed. Select the component's row, not one inside it.
# in assembly_inner, passed to else
ui-assembly-state-select-the-components-to-suppress = Select the components to suppress
# in assembly_inner, passed to else
ui-assembly-state-unsuppress = Unsuppress
# in assembly_inner, passed to else
ui-assembly-state-unsuppressing = Unsuppressing
# in assembly_inner, passed to ok_or
ui-assembly-state-move-or-rotate-component-is-not = Move or Rotate Component is not open
# in assembly_inner, passed to Err
ui-assembly-state-select-components-to-fix-or-float = Select components to fix or float
# in assembly_inner
ui-assembly-state-fix = Fix
# in assembly_inner
ui-assembly-state-fixing = Fixing
# in assembly_inner
ui-assembly-state-float = Float
# in assembly_inner
ui-assembly-state-floating = Floating
# Make Flexible or Make Rigid run with no sub-assembly selected
ui-assembly-state-select-a-sub-assembly = Select a sub-assembly
# names what failed, or is being done
ui-assembly-state-make-flexible = Make Flexible
# $n: how many sub-assemblies
ui-assembly-state-making-flexible = Making the { $n ->
    [one] sub-assembly
   *[other] sub-assemblies
} flexible
ui-assembly-state-make-rigid = Make Rigid
ui-assembly-state-making-rigid = Making the { $n ->
    [one] sub-assembly
   *[other] sub-assemblies
} rigid
# in assembly_inner, passed to Err
ui-assembly-state-it-is-inside-something-hidden-show = This is inside something that is hidden. Show that first.
# in assembly_inner, passed to Err
ui-assembly-state-select-components-to-hide-or-show = Select components to hide or show
# in assembly_inner, passed to ok_or
ui-assembly-state-pick-two-entities-first = Select two entities first
# in assembly_inner, passed to ok_or
ui-assembly-state-the-mate-tool-is-not-open = The Mate tool is not open
# in assembly_inner, passed to Err
ui-assembly-state-display-name-does-not-take-these = { $display_name } does not work with this selection. Select other geometry or another mate.
# in assembly_inner, passed to Err
ui-assembly-state-this-mate-has-no-alignment-to = This mate does not have an alignment to flip
# in assembly_inner, passed to Err
ui-assembly-state-only-a-distance-or-a-tangent = Only a distance, or a tangent to a flat face, can be flipped to the other side
# in assembly_inner, passed to Err
ui-assembly-state-align-axes-takes-an-origin-on = Select two origins for Align Axes
# in assembly_inner, passed to Err
ui-assembly-state-id-is-not-built-yet = { $id } is not supported yet
# in new_assembly, passed to named
ui-assembly-state-creating-label = Creating { $label }
# in new_assembly, passed to Failed
ui-assembly-state-new-assembly = New Assembly
# in open_assembly_showcase, passed to Err
ui-assembly-state-the-assembly-showcase-needs-a-real = The assembly showcase needs the modelling engine. The test engine makes no parts.
# in open_assembly_showcase, passed to named
ui-assembly-state-building-the-assembly-showcase = Building the assembly showcase
# in open_assembly_showcase, passed to Some
ui-assembly-state-the-e = The { $e }
# in open_assembly_showcase, passed to Failed
ui-assembly-state-open-assembly-showcase = Open Assembly Showcase
# in refresh_assembly, passed to set
ui-assembly-state-drawing = Drawing
# in refresh_assembly, passed to Failed
ui-assembly-state-show-the-assembly = Show the assembly
# in set_inner_hidden, passed to hide
ui-assembly-state-hide = Hide
# in set_inner_hidden, passed to else
ui-assembly-state-show = Show
# in set_components_mesh, passed to Failed
ui-assembly-state-mesh-quality = Mesh Quality
# in isolate, passed to Err
ui-assembly-state-select-the-components-to-isolate = Select the components to isolate
# in isolate, passed to Err
ui-assembly-state-select-components-that-show-to-isolate = Select visible components to isolate them
# in isolate, passed to Some
ui-assembly-state-levels-n-component-else-showing = { $levels }: { $n } { $n ->
    [one] component
   *[other] components
} showing
# in toggle_transparent, passed to Err
ui-assembly-state-select-the-components-to-make-transparent = Select the components to make transparent
# in toggle_transparent, passed to opaque
ui-assembly-state-opaque-again-clicks-land-on-it = Opaque again. You can select { $n ->
    [one] it
   *[other] them
} in the view.
# in toggle_transparent, passed to else
ui-assembly-state-clicks-now-go-through-it-right = { $n ->
    [one] Transparent. Clicks now pass through it. To select it again, right-click its row in the Outliner and choose Make Opaque.
   *[other] Transparent. Clicks now pass through them. To select them again, right-click their rows in the Outliner and choose Make Opaque.
}
# in isolate_out_hint, passed to map
ui-assembly-state-press-k-with-nothing-selected-to = Press { $k } with nothing selected to go up one level
# in exit_isolate, passed to left
ui-assembly-state-isolate-is-off = Isolate is off
# in reorder_rows, passed to Failed
ui-assembly-state-reorder = Reorder
# in insert_component, passed to ok_or
ui-assembly-state-there-is-no-such-part-open = That part is not open
# in insert_component, passed to Err
ui-assembly-state-label-is-not-a-part = { $label } is not a part
# in insert_component, passed to say_status
ui-assembly-state-save-label-first-an-assembly-links = Save { $label } first. An assembly links to the files of its parts.
# in insert_component, passed to Err
ui-assembly-state-it-has-no-file-yet-save = This assembly has not been saved yet. Save it first.
# in insert_component, passed to unwrap_or_else
ui-assembly-state-component = Component
# in split_part, passed to ok_or
ui-assembly-state-select-a-component-to-split = Select a component to split
# in split_part, passed to Err
ui-assembly-state-display-name-is-one-body-already = { $display_name } has only one body
# in split_part, passed to Err
ui-assembly-state-display-name-has-one-solid-body = { $display_name } has only one solid body, so the body is the whole part
# in split_part, passed to Failed
ui-assembly-state-split-part = Split Part
# in split_tick, passed to ok_or
ui-assembly-state-split-part-is-not-open = Split Part is not open
# in split_tick, passed to Err
ui-assembly-state-the-part-has-no-body-body = The part does not contain a body { $body }
# in split_tick, passed to Err
ui-assembly-state-at-least-one-body-is-kept = At least one body must be ticked
# in split_accept, passed to ok_or
ui-assembly-state-still-reading-the-parts-bodies = Loading the part's bodies…
# in split_accept, passed to assembly_job
ui-assembly-state-splitting-the-part = Splitting the part
# in insert_split, passed to ok_or
ui-assembly-state-pick-a-part-to-insert-first = Select a part to insert first
# in insert_split, passed to Err
ui-assembly-state-it-is-still-going-in = Wait for the component to finish loading
# in insert_split, passed to ok_or
ui-assembly-state-only-an-insert-splits = Only an insert splits
# in insert_tick, passed to ok_or
ui-assembly-state-turn-on-split-parts-first = Turn on Split parts first
# in insert_tick, passed to Err
ui-assembly-state-at-least-one-body-goes-in = At least one body must be ticked
# in insert_redo, passed to assembly_job
ui-assembly-state-insert-components = Insert Components
# in insert_redo, passed to assembly_job
ui-assembly-state-inserting-components = Inserting components
# in insert_redo, passed to assembly_job: the pill while a part goes in
ui-assembly-state-inserting-label = Inserting { $label }
# in insert_redo, passed to transaction_begin
ui-assembly-state-insert-label = Insert { $label }
# in place_accept
ui-assembly-state-paste = Paste
# in component_clipboard_command, passed to Err
ui-assembly-state-copied-in-another-assembly-paste-puts = These components were copied in another assembly and can only be pasted there. To use the parts here, use Insert Components.
# in component_clipboard_command, passed to Err
ui-assembly-state-nothing-copied-yet-select-components-and = Nothing has been copied yet. Select components and copy them first.
# in component_clipboard_command, passed to paste_components
ui-assembly-state-duplicate = Duplicate
# in copyable, passed to inside
ui-assembly-state-select-the-components-row-to-copy = Select the component's row to copy
# in the copy commands: Duplicate with nothing selected
ui-assembly-state-select-something-to-duplicate = Select something to duplicate
# in copyable, passed to Err
ui-assembly-state-display-name-is-not-found-so = { $display_name } is missing, so it cannot be copied. Locate it first.
# in copy_components
ui-assembly-state-copied-what-k-pastes-them = { $what } copied · { $k } pastes { $n ->
    [one] it
   *[other] them
}
# in copy_components
ui-assembly-state-copied-what = { $what } copied
# in paste_components, passed to Err
ui-assembly-state-what-was-copied-is-no-longer = The components you copied are no longer in the assembly
# in paste_components
ui-assembly-state-copying-count-components = { $copying } { $count } Components
# in paste_components, passed to assembly_job
ui-assembly-state-pasting-components = Pasting components
# in take_open_parts, passed to assembly_job
ui-assembly-state-update-the-assembly = Update the assembly
# in take_open_parts, passed to assembly_job
ui-assembly-state-updating-the-assembly = Updating the assembly
# in replace_components, passed to assembly_job
ui-assembly-state-change-the-version-used = Change the version used
# in replace_components, passed to assembly_job
ui-assembly-state-changing-the-version-used = Changing the version used
# in rename_assembly_item, passed to Err
ui-assembly-state-select-a-component-or-a-mate = Select a component or a mate to rename
# in locate_part, passed to ok_or
ui-assembly-state-select-the-component-whose-part-is = Select the component with the missing part
# in locate_part, passed to Err
ui-assembly-state-label-is-not-missing-open-part = { $label } is not missing. Use Open Part to open it.
# in locate_part, passed to assembly_job
ui-assembly-state-locate-part = Locate Part
# in locate_part, passed to assembly_job
ui-assembly-state-locating-the-part = Locating the part
# in open_part_of_selection, passed to Err
ui-assembly-state-label-is-missing-open-the-assembly = { $label } is missing. Open the assembly that contains it to locate it.
# in open_part_of_selection, passed to ok_or
ui-assembly-state-select-a-component-to-open-its = Select a component to open its part
# in open_part_of_selection, passed to Err
ui-assembly-state-label-is-missing-it-was-not = { $label } is missing. It was not found at { $to_string }. Use Locate… to find it.
# in open_part_of_selection, passed to ok_or_else
ui-assembly-state-label-has-no-file-to-open = { $label } does not have a file to open
# in apply_assembly_reply, passed to goes_on
ui-assembly-state-mate-kept-pick-two-more-entities = Mate applied · Select two more entities, or press Esc
# in apply_assembly_reply, passed to else
ui-assembly-state-mate-kept = Mate applied
# in apply_assembly_reply, passed to say_status
ui-assembly-state-pattern-kept = Pattern applied
# in apply_assembly_reply
ui-assembly-state-name-by-d = { $name } (by { $d })
# in apply_assembly_reply, passed to say_status
ui-assembly-state-what-failed-message = { $what } failed: { $message }
# in skip_instance, passed to transaction_begin
ui-assembly-state-skip-instance = Skip Instance
# in pattern_pick, passed to Err
ui-assembly-state-click-a-copy-this-pattern-places = Select a copy made by this pattern to skip it
# a component pattern's direction or axis: the Origin's row clicked, which
# opens to show its X, Y and Z axes
ui-assembly-state-pick-one-of-the-origins-axes = Select one of the Origin's axes
# in pattern_pick, passed to Err
ui-assembly-state-by-places-display-name-pick-a = { $display_name } was made by { $by }. Select a component that it does not copy.
# in pattern_build, passed to editing
ui-assembly-state-edit-label = Edit { $label }
# in pattern_accept, passed to Err
ui-assembly-state-fix-the-value-first = Fix the value first
# in pattern_close, passed to named
ui-assembly-state-patterning = Patterning
# in pattern_close, passed to Failed
ui-assembly-state-component-pattern = Component Pattern
# in edit_mate, passed to ok_or
ui-assembly-state-that-is-not-a-mate = That is not a mate
# in pick_datum, passed to ok_or
ui-assembly-state-which-components = No component was given
# in pick_datum, passed to ok_or
ui-assembly-state-which-plane-axis-or-origin = Choose a plane, an axis or the origin
# in pick_datum, passed to Err
ui-assembly-state-that-component-is-no-longer-in = That component is no longer in the assembly
# in transform_accept, passed to unwrap_or_else
ui-assembly-state-select-a-floating-component-to-move = Select a floating component to move it
# in mate_progress, passed to Some
ui-assembly-state-a-mate-takes-flat-and-round = Select a flat or round face, a straight or round edge, or a vertex
# in mate_close, passed to named
ui-assembly-state-solving-the-mates = Solving the mates
# in mate_close, passed to Failed
ui-assembly-state-mate = Mate
# in assembly_stays, passed to then
ui-assembly-state-display-name-is-fixed-float-it = { $display_name } is fixed. Use Float before you move it.
# in assembly_drag_begin, passed to Failed
ui-assembly-state-reading-the-mates = Reading the mates
# in send_move_with, passed to turns
ui-assembly-state-rotate-component = Rotate Component
# in send_move_with, passed to else
ui-assembly-state-move-component = Move Component
# in missing_parts_toast
ui-assembly-state-one-is-missing = { $one } is missing
# in missing_parts_toast
ui-assembly-state-count-parts-are-missing = { $count } parts are missing
# in missing_parts_toast
ui-assembly-state-join-inside-a-sub-assembly-open = { $join } are inside a sub-assembly. Open that assembly to locate them.
# in missing_parts_toast, passed to path
ui-assembly-state-label-was-not-at-p-nor = { $label } was not found at { $p }, in an open tab or next to the assembly
# in missing_parts_toast, passed to path
ui-assembly-state-label-has-no-file-to-look = { $label } was never saved to a file
# in missing_parts_toast
ui-assembly-state-detail-locate-on-its-row-finds = { $count ->
    [one] { $detail }. Use Locate… on its row to find it.
   *[other] { $detail }. Use Locate… on each row to find its file.
}
# in delete_assembly_items, passed to Err
ui-assembly-state-nothing-to-delete = Select something to delete
# in delete_assembly_items, passed to Err
ui-assembly-state-by-places-display-name-delete-by = { $display_name } was made by { $by }. Delete { $by }, or reduce its number of instances.
# in delete_assembly_items, passed to Err
ui-assembly-state-select-components-or-mates-to-delete = Select components or mates to delete
# in delete_assembly_items
ui-assembly-state-delete-one = Delete { $one }
# in delete_assembly_items
ui-assembly-state-delete-count-items = Delete { $count } items
# in delete_assembly_items, passed to named
ui-assembly-state-deleting = Deleting
# in delete_assembly_items, passed to Failed
ui-assembly-state-delete = Delete
# in assembly_hint
ui-assembly-state-copying-click-where-they-go = { $copying }: click to place the copies
# in assembly_hint
ui-assembly-state-takes-them-out = removes them
# in assembly_hint
ui-assembly-state-copying-click-where-it-goes = { $copying }: click to place the copy
# in assembly_hint
ui-assembly-state-takes-it-out = removes it
# in assembly_hint
ui-assembly-state-insert-components-click-where-it-goes = Insert Components: click to place the component
# in assembly_hint
ui-assembly-state-change-the-spacing-or-the-count = Change the spacing or the number of instances
# in assembly_hint, passed to turns
ui-assembly-state-rotate = Rotate
# in assembly_hint, passed to else
ui-assembly-state-move = Move
# in assembly_hint, passed to Some
ui-assembly-state-what-x-y-or-z-holds = { $what } · Press X, Y or Z to lock an axis · Type a value to set the distance · Press - to reverse it
# in assembly_hint, passed to key_does
ui-assembly-state-puts-it-back = unsuppresses it
# in assembly_hint, passed to Some
ui-assembly-state-dragging-the-mates-hold-it-where = Dragging within the mates
# in assembly_hint, passed to Some
ui-assembly-state-count-selected-inside-components = { $count } selected inside components
# in assembly_hint, passed to with_key
ui-assembly-state-open-part = Open Part
# in assembly_hint, in Open Part's place where the component selected is an assembly
ui-assembly-state-open-assembly = Open Assembly
# in assembly_hint, passed to Some
ui-assembly-state-label-double-click-or-edit-pattern = { $label }: double-click to edit it · Delete also removes its copies
# in assembly_hint
ui-assembly-state-label-what-it-mates-is-gone = { $label }: the mated geometry no longer exists · Double-click or use Re-attach to select another · Suppress · Delete
# in assembly_hint, passed to else
ui-assembly-state-label-double-click-or-edit-mate = { $label }: double-click or use Edit Mate to change it · Suppress · Delete
# in assembly_hint, passed to Some
ui-assembly-state-insert-brings-parts-in = { $insert } brings parts in
# in assembly_hint, passed to Some
ui-assembly-state-mate-puts-them-together = { $mate } puts them together
# in assembly_hint, passed to Some
ui-assembly-state-drag-a-floating-component-to-move = drag a floating component to move it
# in assembly_hint, passed to Some
ui-assembly-state-fix-or-float = Fix or Float
# in assembly_hint, passed to Some
ui-assembly-state-double-click-a-face-to-edit = double-click a face to edit its part in context
# in assembly_hint, passed to Some
ui-assembly-state-drag-to-move-it = drag to move it
# in assembly_hint, in the place of "drag to move it" where the component selected is fixed
ui-assembly-state-fixed-float-it-to-move = Use Float before you move it
# in assembly_hint, passed to Some
ui-assembly-state-n-components = { $n } components
# in assembly_hint, passed to Some
ui-assembly-state-isolate = Isolate
# in assembly_hint, passed to key_does
ui-assembly-state-cancels = cancels
# in assembly_hint, passed to key_does
ui-assembly-state-hides = hides
# in missing_parts_toast: parts whose copy in Imbrex's cache is gone, Imbrex connected; $names: few_names_text, $count how many
ui-assembly-state-imbrex-no-longer-has-names = { $names } { $count ->
    [one] is
   *[other] are
} no longer in { -pdm } and not on this computer
# in missing_parts_toast: as above, Imbrex not connected
ui-assembly-state-names-are-not-on-this-computer = { $names } { $count ->
    [one] is
   *[other] are
} not on this computer. { -pdm } will download { $count ->
    [one] it
   *[other] them
} when you are connected.
# in none_own: why Split Part… or a split insert has nothing to split off; $part is the part's name
ui-assembly-state-none-of-part-s-bodies-is = None of the bodies in { $part } are set as their own part. Open { $part } and choose Role › Its Own Part for each body that is a part.
# in insert_component: the part or assembly { $label } is open in another tab, with a tool or a sketch open in it
ui-assembly-state-finish-in-label-first = Finish what you are doing in { $label } first
# in run for mate.limits: the kind chosen has no value to limit
ui-assembly-state-only-a-distance-or-an-angle = Only a Distance or an Angle mate can have limits
# in say_stops, in the status bar while a component is dragged: "Angle1 is at its maximum, 90°"
ui-assembly-state-mate-is-at-its-maximum = { $mate } is at its maximum, { $at }
# in say_stops
ui-assembly-state-mate-is-at-its-minimum = { $mate } is at its minimum, { $at }
