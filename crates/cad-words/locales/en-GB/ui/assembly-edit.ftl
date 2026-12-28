### Text of crates/cad-ui/src/assembly_edit.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in components_said, passed to names
ui-assembly-edit-count-components = { $count ->
    [one] { $count } component
   *[other] { $count } components
}
# in value_label, passed to motion
ui-assembly-edit-distance-along-axis = Distance along { $axis }
# in value_label, passed to motion
ui-assembly-edit-angle-about-axis = Angle about { $axis }
# in title, passed to editing
ui-assembly-edit-circular-component-pattern = Circular Component Pattern
# in title, passed to editing
ui-assembly-edit-linear-component-pattern = Linear Component Pattern
# in ok_waits, passed to circular
ui-assembly-edit-pick-an-axis-to-turn-about = Select an axis to rotate about
# in ok_waits, passed to else
ui-assembly-edit-pick-a-direction = Select a direction
# in ok_waits, passed to Some
ui-assembly-edit-pick-the-components-to-copy = Select the components to copy
# in ok_waits: a linear component pattern's Direction 2 is on and nothing is selected for it
ui-assembly-edit-pick-direction-2-or-turn-it = Select Direction 2, or turn it off
# in ok_waits, passed to Some
ui-assembly-edit-change-what-it-cannot-make = Change the setting that caused the error
# in commit_entry, passed to circular
ui-assembly-edit-the-angle-must-be-more-than = The angle must be more than 0°
# in commit_entry, passed to else
ui-assembly-edit-the-spacing-must-be-more-than = The spacing must be more than 0
# in commit_entry, passed to Some
ui-assembly-edit-the-angle-is-360-at-the = The angle must be at most 360°
# in commit_entry, passed to Some
ui-assembly-edit-the-count-is-a-whole-number = The number of instances must be a whole number from 2 to 1000
# in pick, passed to Refused
ui-assembly-edit-mate-two-different-components-pick-on = Mate needs two different components. Select another one.
# in choose, passed to Some
ui-assembly-edit-these-cannot-be-mated = These cannot be mated
# in ok_waits, passed to Some
ui-assembly-edit-pick-another-entity-in-place-of = Select another entity to replace the missing one
# in ok_waits, passed to Some
ui-assembly-edit-pick-the-two-entities-it-mates = Select the two entities to mate
# in ok_waits, passed to Some
ui-assembly-edit-pick-a-second-entity-on-another = Select a second entity on another component
# in ok_waits, passed to unwrap_or_else
ui-assembly-edit-working-out-what-these-take = Finding which mates apply…
# in commit_entry, passed to Some
ui-assembly-edit-a-distance-cannot-be-negative = A distance cannot be negative
# in commit_entry, passed to Some
ui-assembly-edit-an-angle-is-between-0-and = An angle must be between 0° and 180°
# in outside: a value typed for a mate with limits; $what is angle or distance
ui-assembly-edit-the-value-must-be-between = { $what ->
    [angle] The angle must be between { $least } and { $most }
   *[distance] The distance must be between { $least } and { $most }
}
# in outside: a mate with a minimum alone
ui-assembly-edit-the-value-must-be-at-least = { $what ->
    [angle] The angle must be at least { $least }
   *[distance] The distance must be at least { $least }
}
# in outside: a mate with a maximum alone
ui-assembly-edit-the-value-must-be-at-most = { $what ->
    [angle] The angle must be at most { $most }
   *[distance] The distance must be at most { $most }
}
# in limits_text: a mate's row in the Outliner, its limits: "0° to 90°"
ui-assembly-edit-least-to-most = { $least } to { $most }
# in limits_text: a mate with a minimum alone: "From 10 mm"
ui-assembly-edit-from-least = From { $least }
# in limits_text: a mate with a maximum alone: "Up to 90°"
ui-assembly-edit-up-to-most = Up to { $most }
# in hint
ui-assembly-edit-edit-mate-an-entity-it-took = Edit Mate: a selected entity no longer exists on its part · Select another to replace it
# in hint
ui-assembly-edit-mate-pick-a-face-edge-vertex = Mate: select a face, edge, vertex or plane of one component, or a component in the tree to lock it
# in hint
ui-assembly-edit-mate-pick-a-face-edge-vertex-2 = Mate: select a face, edge, vertex or plane of another component, or one of the assembly's planes
# in hint
ui-assembly-edit-mate-working-out-what-these-take = Mate: finding which mates apply…
# in hint, passed to push
ui-assembly-edit-pick-another-entity-to-replace-one = select another entity to replace a selected one
# in hint, passed to map
ui-assembly-edit-a-flips-the-alignment = { $a } flips the alignment
# in hint, passed to map
ui-assembly-edit-c-cancels = { $c } cancels
# in preview_status
ui-assembly-edit-redundant-the-other-mates-already-hold = Redundant. The other mates already define this.
# in preview_status
ui-assembly-edit-both-components-are-fixed = Unable to move either component, because both are fixed. Float one of them first.
# in preview_status: the mate being made conflicts and no other mate is named
ui-assembly-edit-over-defines-the-assembly-the-other = Over-defines the assembly. It conflicts with the other mates.
# in preview_status, passed to else
ui-assembly-edit-over-defines-the-assembly-it-fights = Over-defines the assembly. It conflicts with { $join }.
# in preview_status
ui-assembly-edit-cannot-be-solved-message = Unable to solve: { $message }
# in lost_text, passed to push
ui-assembly-edit-one-missing = { $one } missing
# in lost_text, passed to push
ui-assembly-edit-count-parts-missing = { $count } parts missing
# in lost_text, passed to push
ui-assembly-edit-one-broken = { $one } broken
# in lost_text, passed to push
ui-assembly-edit-count-mates-broken = { $count } mates broken
# in lost_text, passed to line
ui-assembly-edit-display-name-fails-at-line-l = { $display_name } failed at line { $l }
# in lost_text, passed to line
ui-assembly-edit-display-name-fails = { $display_name } fails
# in lost_text, passed to push
ui-assembly-edit-count-components-fail = { $count } components fail
# in solve_text
ui-assembly-edit-under-defined-dof-free = Under Defined · { $dof } free to move
# in solve_text
ui-assembly-edit-over-defined-join = Over Defined · { $join }
# in solve_text
ui-assembly-edit-not-solved-message = Not Solved · { $message }
# in component_state, passed to missing
ui-assembly-edit-missing = Missing
# in component_state, passed to fixed
ui-assembly-edit-fixed = Fixed
# in component_state, passed to over
ui-assembly-edit-floating-over-defined = Floating · over-defined
# in component_state
ui-assembly-edit-floating-dof-free = Floating · { $dof } free
# in component_state, passed to else
ui-assembly-edit-floating-held-by-its-mates = Floating · positioned by its mates
# in props, passed to unwrap_or_else
ui-assembly-edit-mate = Mate
# in props
ui-assembly-edit-display-name-preview = { $display_name } · Preview
# in props
ui-assembly-edit-picking-entities = Selecting entities
# in props
ui-assembly-edit-plane = Plane
# in props
ui-assembly-edit-axis = Axis
# in props, passed to else
ui-assembly-edit-point = Point
# in props
ui-assembly-edit-of = Of
# in props
ui-assembly-edit-picked = Selected
# in props, passed to Props
ui-assembly-edit-mate-takes-it-as-it-takes = You can mate to it as you would to a face, an edge or a vertex
# in props
ui-assembly-edit-reference = Reference
# in props
ui-assembly-edit-type = Type
# in props
ui-assembly-edit-between = Between
# in props
ui-assembly-edit-component-and-component2 = { $component } and { $component2 }
# in props
ui-assembly-edit-angle = Angle
# in props
ui-assembly-edit-distance = Distance
# in props
ui-assembly-edit-alignment = Alignment
# in props
ui-assembly-edit-state = State
# in props, passed to suppressed
ui-assembly-edit-suppressed = Suppressed
# in props, passed to status
ui-assembly-edit-holds = Satisfied
# in props, passed to status
ui-assembly-edit-redundant = Redundant
# in props, passed to status
ui-assembly-edit-broken-message = Broken. { UPPER_FIRST($message) }.
# in props, passed to suppressed
ui-assembly-edit-mate-display-name-suppressed = Mate · { $display_name } · suppressed
# in props, passed to else
ui-assembly-edit-mate-display-name = Mate · { $display_name }
# in props, passed to Props
ui-assembly-edit-double-click-in-the-tree-also = You can also double-click it in the tree to edit it
# in props, passed to new
ui-assembly-edit-edit-mate = Edit Mate
# in props, passed to suppressed
ui-assembly-edit-unsuppress = Unsuppress
# in props, passed to else
ui-assembly-edit-suppress = Suppress
# in props
ui-assembly-edit-part = Part
# in props
ui-assembly-edit-file = File
# in the same row, for a virtual part, which has no file of its own
ui-assembly-edit-this-assemblys = This assembly's
# in props
ui-assembly-edit-f-not-found = { $f } (not found)
# in props
ui-assembly-edit-none = None
# in props
ui-assembly-edit-shown = Shown
# in props
ui-assembly-edit-hidden = Hidden
# in props
ui-assembly-edit-with-other = with { $other }
# in props, passed to suppressed
ui-assembly-edit-with-suppressed = { $with } · suppressed
# in props
ui-assembly-edit-none-yet = None yet
# in props, passed to new
ui-assembly-edit-locate = Locate…
# in props, passed to new
ui-assembly-edit-open-part = Open Part
# the same button where the component is a sub-assembly
ui-assembly-edit-open-assembly = Open Assembly
# in props, passed to new
ui-assembly-edit-float = Float
# in props, passed to new
ui-assembly-edit-fix = Fix
# in props, passed to Props
ui-assembly-edit-component-else-hidden = Component · { $else }{ $hidden }
# in props, passed to else
ui-assembly-edit-floating = Floating
# in props, passed to else
ui-assembly-edit-hidden-2 = {" "}· hidden
# in props, passed to missing
ui-assembly-edit-locate-finds-its-parts-file = Use Locate… to find the part's file
# in props, passed to else
ui-assembly-edit-double-click-its-row-to-open = Double-click the row to open the part
# the same where the component is a sub-assembly
ui-assembly-edit-double-click-to-open-the-assembly = Double-click the row to open the assembly
# in props
ui-assembly-edit-component = Component
# in props
ui-assembly-edit-mates = Mates
# in props, passed to new
ui-assembly-edit-isolate = Isolate
# in props, passed to Props
ui-assembly-edit-selected = Selected
# in props, passed to Props
ui-assembly-edit-shift-click-adds-esc-clears = Shift-click adds · Esc clears
# in props
ui-assembly-edit-components = Components
# in props, passed to Props
ui-assembly-edit-assembly-empty = Assembly · empty
# in props, passed to Props
ui-assembly-edit-parts-saved-to-a-file-go = Insert parts that are saved to a file
# in props, passed to new
ui-assembly-edit-insert-components = Insert Components
# in props
ui-assembly-edit-definition = Definition
# in props
ui-assembly-edit-n-fixed-fixed = { $n } · { $fixed } fixed
# in props: the assembly's components, some of them suppressed
ui-assembly-edit-n-fixed-and-suppressed = { $n } · { $fixed } fixed · { $suppressed } suppressed
# in props
ui-assembly-edit-count-suppressed-suppressed = { $count } · { $suppressed } suppressed
# in props, passed to Props
ui-assembly-edit-assembly-components-mates = Assembly · { $components ->
    [one] { $components } component
   *[other] { $components } components
} · { $mates ->
    [one] { $mates } mate
   *[other] { $mates } mates
}
# in props, passed to Props
ui-assembly-edit-select-a-component-or-a-mate = Select a component or a mate to see it here
# in props
ui-assembly-edit-status = Status
# in side_text
ui-assembly-edit-whole = Whole
# in side_text
ui-assembly-edit-flat-face-a = Flat face { $a }
# in side_text
ui-assembly-edit-flat-face = Flat face
# in side_text
ui-assembly-edit-round-face-radius = Round face Ø{ $radius }
# in mate_detail: a face round about an axis at no one radius, a cone's or a ring's
ui-assembly-edit-tapered-face = Tapered face
# in side_text
ui-assembly-edit-round-edge-radius = Round edge Ø{ $radius }
# in side_text
ui-assembly-edit-edge-along-trim-start-matches = Edge along { $trim_start_matches }
# in side_text
ui-assembly-edit-straight-edge = Straight edge
# in side_text
ui-assembly-edit-vertex = Vertex
# in side_text
ui-assembly-edit-ball-radius = Ball Ø{ $radius }
# in mate_detail
ui-assembly-edit-label-a-of-first-b-of = { $label }: { $a } of { $first } ↔ { $b } of { $second }
# in props, passed to status
ui-assembly-edit-over-defines = Over-defines
# in props, passed to new
ui-assembly-edit-re-attach = Re-attach
