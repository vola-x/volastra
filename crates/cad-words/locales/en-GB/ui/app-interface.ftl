### Text of crates/cad-ui/src/app_interface.rs: a part's sketches, planes, axes and points offered to other
### parts, and its copies of theirs.

# menu of a sketch, plane, axis, point or surface body, and the failed command's name
ui-app-interface-add-to-interface = Add to Interface
# menu of an item in the interface, and the failed command's name
ui-app-interface-remove-from-interface = Remove from Interface
# menu of another part's item, and the failed command's name
ui-app-interface-use-in-this-part = Use in This Part
# menu of a copy whose source has changed, and the failed command's name
ui-app-interface-update = Update
# menu of a copy whose part sits elsewhere in the assembly now
ui-app-interface-move-to-assembly-position = Move to Assembly Position
# menu of a copy, and the failed command's name
ui-app-interface-break-link = Break Link
# Edit on a copy, refused. $label: the copy; $part: the part it is from
ui-app-interface-label-is-from-part = Unable to edit { $label }. Edit it in { $part }, or break the link.
# part.show_interfaces with no part edited in context
ui-app-interface-edit-a-part-in-the-context = Edit a part in the context of an assembly first
ui-app-interface-open-a-part-first = Open a part first
# in an algorithmic part
ui-app-interface-only-a-part-has-an-interface = An algorithmic part cannot have an interface
# interface.add with nothing it can take selected
ui-app-interface-select-a-sketch-plane-axis-or-point = Select a sketch, plane, axis, point or surface. Standard planes and axes and the origin cannot be added.
# interface.remove with nothing of the interface selected
ui-app-interface-select-an-item-of-the-interface = Select an item in the interface
# interface.use of an item the assembly no longer has
ui-app-interface-that-item-is-gone = That item is no longer in the assembly
ui-app-interface-this-part-uses-it-already = This part already uses it
# interface.update outside an assembly that has the part it is from
ui-app-interface-update-it-in-an-assembly = Unable to update. Open an assembly that contains both parts, and edit this part there.
ui-app-interface-still-reading-it = That item is still loading. Try again.
# interface.update or break_link with no copy selected
ui-app-interface-select-an-item-from-another-part = Select an item from another part
# the task while a copy is made. $label: the item
ui-app-interface-adding-label = Adding { $label }…
# the task while a part's copies are moved to where their part is. $label: the part
ui-app-interface-updating-label = Updating { $label }…
# toast title: a part not updated after a move in the assembly. $label: the part
ui-app-interface-unable-to-update-label = Unable to update { $label }
# why, in that toast. $label: the part
ui-app-interface-label-has-no-file = { $label } does not have a file to open
# why a listed part cannot be updated
ui-app-interface-nothing-of-it-is-offered = The items it uses are no longer in the interface
# interface.update_moved with no assembly showing
ui-app-interface-open-an-assembly-first = Open an assembly first
# interface.update_moved with nothing out of place
ui-app-interface-every-reference-is-in-place = Every part matches the assembly
