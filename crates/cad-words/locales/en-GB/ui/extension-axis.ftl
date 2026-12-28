### Text of crates/cad-ui/src/extension_axis.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in axis_hint, passed to straight
ui-extension-axis-edge-label-click-to-pick-it = { $edge_label }: click to select it
# in axis_hint, passed to map
ui-extension-axis-label-click-to-pick-it = { $label }: click to select it
# in axis_hint
ui-extension-axis-click-label-in-the-view-control = Click { $label } in the view: { $control }
# in edge_label, passed to map
ui-extension-axis-edge-of-name = Edge of { $name }
# in edge_label, passed to unwrap_or_else
ui-extension-axis-edge = Edge
# in axis_pick_of, passed to ok_or
ui-extension-axis-no-such-edge = That edge does not exist
# in axis_pick_of, passed to Err
ui-extension-axis-label-takes-an-axis-not-an = { $label } needs an axis, not an edge
# in axis_pick_of, passed to AxisPick
ui-extension-axis-edge-units = Edge · { $units }
# in axis_pick_of, passed to ok_or
ui-extension-axis-no-such-axis = That axis does not exist
# in axis_pick_of, passed to Err
ui-extension-axis-label-takes-an-edge-not-an = { $label } needs an edge, not an axis
# in takes
ui-extension-axis-a-straight-edge-or-an-axis = a straight edge or an axis
# in takes
ui-extension-axis-a-straight-edge = a straight edge
# in takes
ui-extension-axis-an-axis = an axis
# in curved, passed to String
ui-extension-axis-that-edge-is-curved-pick-c = That edge is curved. Select { $c }.
# in ext_axis_command, passed to Err
ui-extension-axis-extension-pick-axis-needs-an-id = extension.pick_axis needs an id
# in ext_axis_command, passed to Err
ui-extension-axis-the-extension-is-not-running-start = The extension is not running. Use Start Again first.
# in ext_axis_command, passed to Err
ui-extension-axis-no-axis-to-pick-for-field = There is no axis to select for { $field } here
# in ext_pick_axis, passed to ok_or
ui-extension-axis-no-extension-tab-is-showing = No extension tab is open
# in ext_pick_axis, passed to ok_or
ui-extension-axis-nothing-here-waits-for-an-edge = There is nothing here that needs an edge or an axis
# in ext_pick_axis, passed to ok_or_else
ui-extension-axis-the-part-has-no-edge = The part does not have an edge { $edge }
# in ext_pick_axis, passed to ok_or_else
ui-extension-axis-the-part-has-no-axis-axis = The part does not have an axis { $axis }
