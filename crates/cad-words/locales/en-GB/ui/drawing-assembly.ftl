### Text of crates/cad-ui/src/drawing_assembly.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in how_to_hide, passed to hide_key
ui-drawing-assembly-pick-a-components-line-and-press = select a component's line and press { $k } to hide it
# in how_to_hide, passed to hide_key
ui-drawing-assembly-pick-a-components-line-then-hidden = select a component's line and use Hidden Lines
# in none_hidden, passed to String
ui-drawing-assembly-none-hide-key-here = None. To hide one, { $hide_key } here.
# in add_bom, passed to ok_or
ui-drawing-assembly-a-bill-of-materials-lists-an = A bill of materials needs an assembly. This drawing only shows parts.
# in add_bom, passed to ok_or
ui-drawing-assembly-add-a-sheet-for-the-bill = Add a sheet for the bill of materials
# in add_bom, passed to ok_or
ui-drawing-assembly-that-sheet-is-gone = That sheet no longer exists
# the status bar's, a new bill of materials larger than any free place on its sheet
ui-drawing-assembly-no-room-for-the-bill-of = There is no space on this sheet for the bill of materials. Drag it into place, or choose larger paper.
# in add_bom, passed to change
ui-drawing-assembly-bill-of-materials = Bill of Materials
# in auto_balloon, the undo step's name
ui-drawing-assembly-auto-balloon = Auto Balloon
# Auto Balloon's box and the status bar, while it waits for a view: several on the sheet and none selected
ui-drawing-assembly-click-the-view-to-balloon = Click the view of the assembly to put balloons around
# the heading of Auto Balloon's one box
ui-drawing-assembly-view = View
# in auto_balloon, refused: nothing left to number
ui-drawing-assembly-every-part-has-a-balloon = Every part on this sheet already has a balloon
# in auto_balloon, refused: the parts with no balloon show no line in the view
ui-drawing-assembly-no-other-part-shows-in-this-view = The parts without a balloon cannot be seen in this view. Select another view.
# the status bar's, after Auto Balloon
ui-drawing-assembly-added-count-balloons = { $count ->
        [one] Added a balloon
       *[other] Added { $count } balloons
    }
# the status bar's, after Auto Balloon: $names cannot be seen in the view
ui-drawing-assembly-added-count-balloons-unseen = { $unseen ->
        [one] Added { $count } balloons. { $names } cannot be seen in this view
       *[other] Added { $count } balloons. { $unseen } parts cannot be seen in this view: { $names }
    }
# the status bar's, after Auto Balloon, where many cannot be seen: $names the first of them, $more how many others
ui-drawing-assembly-added-count-balloons-many-unseen = Added { $count } balloons. { $unseen } parts cannot be seen in this view: { $names } and { $more } more
# in hide_parts_of_selection
ui-drawing-assembly-hide-one = Hide { $one }
# in hide_parts_of_selection
ui-drawing-assembly-show-one = Show { $one }
# in hide_parts_of_selection
ui-drawing-assembly-hide-components = Hide Components
# in hide_parts_of_selection
ui-drawing-assembly-show-components = Show Components
# in toggle_ghosts, passed to Err
ui-drawing-assembly-no-component-is-hidden-hide-key = No components are hidden. To hide one, { $hide_key }.
# in toggle_ghosts, passed to on
ui-drawing-assembly-show-hidden-components = Show Hidden Components
# in toggle_ghosts, passed to else
ui-drawing-assembly-hide-ghosts = Hide Ghosts
# in set_part_cut, passed to ok_or
ui-drawing-assembly-that-view-is-gone = That view no longer exists
# in set_part_cut, passed to Err
ui-drawing-assembly-only-a-section-view-cuts-components = Components can only be cut in a section view
# in set_part_cut, passed to Err
ui-drawing-assembly-name-is-left-whole-in-the = { $name } is not cut in the parent section, so it cannot be cut here
# in set_part_cut, passed to cut
ui-drawing-assembly-cut-name = Cut { $name }
# in set_part_cut, passed to else
ui-drawing-assembly-exclude-name-from-section = Exclude { $name } from Section
# in exclude_selection_from_section, passed to Err
ui-drawing-assembly-select-a-components-line-in-a = Select a component's line in a section view of the assembly
# in exclude_selection_from_section
ui-drawing-assembly-cut-one = Cut { $one }
# in exclude_selection_from_section
ui-drawing-assembly-exclude-one-from-section = Exclude { $one } from Section
# in exclude_selection_from_section
ui-drawing-assembly-cut-components = Cut Components
# in exclude_selection_from_section
ui-drawing-assembly-exclude-components-from-section = Exclude Components from Section
# in set_part_hatch, passed to Err
ui-drawing-assembly-only-a-section-view-hatches-components = Components can only be hatched in a section view
# in set_part_hatch, passed to Err
ui-drawing-assembly-there-is-no-hatch-style-n = There is no hatch style { $n }
# in set_part_hatch, passed to change
ui-drawing-assembly-hatch-name = Hatch { $name }
# in start_balloon, passed to Err
ui-drawing-assembly-balloons-number-an-assemblys-parts-this = Balloons number the parts of an assembly. This drawing only shows parts.
# in click_balloon, passed to say_pub
ui-drawing-assembly-click-a-components-edge-in-a = Select a component's edge in a view of the assembly
# in click_balloon, passed to say_pub
ui-drawing-assembly-that-is-no-component-of-an = Select a component of the assembly
# in click_balloon, passed to change
ui-drawing-assembly-balloon = Balloon
# in balloon_step, passed to pick
ui-drawing-assembly-click-a-components-edge-in-a-2 = Select a component's edge in a view
# in balloon_step, passed to pick
ui-drawing-assembly-click-where-the-balloon-for-comp = Click to place the balloon for { $comp }
