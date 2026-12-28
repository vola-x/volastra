### Text of crates/cad-ui/src/tool_panel.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in chips
ui-tool-panel-solid = Solid
# in chips
ui-tool-panel-thin = Thin
# in chips
ui-tool-panel-surface = Surface
# in chips
ui-tool-panel-cut = Cut
# in chips
ui-tool-panel-add = Add
# in pick_box_of
ui-tool-panel-regions-regions = Regions  { $regions }
# in pick_box_of
ui-tool-panel-label-count-curve-count-curve-else = { $label }  { $count }  ·  { $curve_count } { $curve_count ->
    [one] curve
   *[other] curves
}
# in pick_box_of: a box of guides whose rows make fewer guides (a Loft's, a Velar's)
ui-tool-panel-label-count-guide-count-guide-else = { $label }  { $count }  ·  { $guide_count } { $guide_count ->
    [one] guide
   *[other] guides
}
# in pick_box_of
ui-tool-panel-region-k-units = Region { $k }  ·  { $units }
# in pick_box_of
ui-tool-panel-region-k = Region { $k }
# in pick_box_of, passed to optional
ui-tool-panel-none-optional = None (optional)
# in pick_box_of, passed to else
ui-tool-panel-none-yet = None yet
# in pick_box_of, passed to whole
ui-tool-panel-whole-sketch-click-regions-to-pick = Whole sketch · Select regions to use only those
# in pick_box_of, passed to waiting_row
ui-tool-panel-next-pick-joins-curve-curve-click = The next curve you select will join curve { $curve }. Click its row to stop.
# in link_on_gap, passed to offered
ui-tool-panel-these-two-touch-at-a-corner = These two touch at a corner · Click to join them into one curve
# in link_on_gap, passed to joined
ui-tool-panel-one-curve-click-to-split-it = One curve · Click to split it here
# in link_on_gap, passed to else
ui-tool-panel-two-curves-click-to-join-this = Two curves · Click to join this row to the one above
# in type_line
ui-tool-panel-type-an-angle = Type an angle
# in type_line
ui-tool-panel-type-how-many = Type how many
# in type_line
ui-tool-panel-type-a-factor = Type a factor
# in type_line
ui-tool-panel-type-a-radius = Type a radius
# in type_line
ui-tool-panel-type-a-size = Type a size
# in type_line
ui-tool-panel-type-an-offset = Type an offset
# in type_line
ui-tool-panel-type-a-depth = Type a depth
# in type_line
ui-tool-panel-type-a-thickness = Type a thickness
# in type_line
ui-tool-panel-type-a-spacing = Type a spacing
# in type_line
ui-tool-panel-type-a-distance = Type a distance
# in keys
ui-tool-panel-apply = Apply
# in keys
ui-tool-panel-leave-as-it-was = Leave as it was
# in keys, passed to typed
ui-tool-panel-esc = Esc
# in keys
ui-tool-panel-edit-a-dimension = Edit a dimension
# in keys, passed to typed
ui-tool-panel-click = Click
# in keys
ui-tool-panel-take-the-whole-run = Select the whole run
# in keys
ui-tool-panel-click-2 = ⌥ Click
# in keys, passed to else
ui-tool-panel-alt-click = Alt Click
# in keys
ui-tool-panel-add-cut = Add / Cut
# in keys
ui-tool-panel-solid-surface = Solid / Surface
# in keys
ui-tool-panel-smaller-larger = Smaller / larger
# in keys
ui-tool-panel-along-x-y-z = Along X / Y / Z
# in keys
ui-tool-panel-reverse = Reverse
# in keys
ui-tool-panel-orientation = Orientation
# in keys
ui-tool-panel-place-pivot = Place pivot
# in keys
ui-tool-panel-next-box = Next box
# in keys, passed to typed
ui-tool-panel-tab = Tab
# in keys, passed to typed
ui-tool-panel-double-click = Double-click

# in a feature's Regions box where the document cannot be changed and the
# feature is only looked at: it uses every region of its sketch
ui-tool-panel-whole-sketch = Whole sketch
