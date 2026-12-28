### Text of crates/cad-ui/src/interface_view.rs: the Outliner's Interface section.

# the section's heading
ui-interface-view-interface = Interface
# over what this part offers
ui-interface-view-offered-to-other-parts = Offered to other parts
# over this part's copies of other parts' items
ui-interface-view-used-from-other-parts = Used from other parts
# over what the other parts in the assembly offer
ui-interface-view-available = Available in this assembly
# after a copy's name: the part it is from has changed it
ui-interface-view-changed = Changed
# after a copy's name: its part sits elsewhere in the assembly now
ui-interface-view-moved = Moved
# after a copy's name: the part it is from no longer offers it
ui-interface-view-not-offered = Not available
# button on a changed copy's row
ui-interface-view-update = Update
# a copy's tooltip. $part: the part it is from
ui-interface-view-from-part = From { $part }
# the same, where the server has the version it is a copy of
ui-interface-view-from-part-version = From { $part } v{ $number }
ui-interface-view-changed-in-part = { $part } has changed. Update to use its latest version.
ui-interface-view-moved-in-assembly = { $part } has moved in the assembly. This part has not changed.
ui-interface-view-part-no-longer-offers-it = { $part } does not have this item in this assembly. This part keeps its copy.
# tooltip of the + on an available item's row
ui-interface-view-use-in-this-part = Use in This Part

## The question after something with references to it has moved in an assembly

# title. $count: how many parts moved
ui-interface-view-update-all-items = Update all items with references to { $count ->
    [one] this part
   *[other] these parts
}?
# under it. $parts: the parts that moved, a list
ui-interface-view-parts-moved = The parts below still use the old position of { $parts } in the assembly.
# after a part's name in the list: it is updated in a tab opened for it
ui-interface-view-opens-in-a-tab = Opens in a tab
# an item in the list. $part: the part it is from
ui-interface-view-item-from-part = from { $part }
# the item's part now offers it no more
ui-interface-view-item-not-offered = Not available
# how far an item is from where it was. $distance and $angle with their units
ui-interface-view-turned-angle = { $distance }, { $angle }
# under the list
ui-interface-view-parts-are-not-saved = The parts are not saved until you save them.
# buttons
ui-interface-view-not-now = Not Now
ui-interface-view-update-all = Update All
# the key on Not Now
ui-interface-view-esc = Esc
