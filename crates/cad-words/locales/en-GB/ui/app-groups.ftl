### Text of crates/cad-ui/src/app_groups.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

ui-app-groups-group = Group
ui-app-groups-ungroup = Ungroup
ui-app-groups-remove-from-group = Remove from Group
ui-app-groups-rename-group = Rename Group
ui-app-groups-move-to-group = Move to Group
ui-app-groups-move-group = Move Group
# in groups_command, passed to Err
ui-app-groups-which-group = No group was given
# in body_drag_over, passed to ok_or
ui-app-groups-open-a-part-first = Open a part first
# in body_drop_row, passed to change_groups
ui-app-groups-reorder-bodies = Reorder Bodies
# in change_groups, passed to Err
ui-app-groups-groups-are-a-parts = Only parts have groups
# in make_group
ui-app-groups-select-what-to-group-first = Select what to group first
# in make_group
ui-app-groups-select-what-you-made-to-group = Select geometry you made to group it. The standard planes and the origin cannot be grouped.
# in make_group, passed to say_status
ui-app-groups-name-made = { $name } made
# in ungroup, passed to Err
ui-app-groups-nothing-selected-is-in-a-group = Nothing selected is in a group
# in remove_from_group, passed to Err
ui-app-groups-select-what-to-take-out-of = Select something to remove from its group
# in select_group, passed to Err
ui-app-groups-no-such-group = That group does not exist
