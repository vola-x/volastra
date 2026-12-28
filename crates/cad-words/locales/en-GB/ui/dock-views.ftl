### Text of crates/cad-ui/src/dock_views.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in carried_name, passed to e
ui-dock-views-the-kind-group = the { $kind } group
# in icon_item
ui-dock-views-title-with-under-under-it = { $title }, with { $under } below it
# in icon_item, passed to e
ui-dock-views-title-a-group-of-count-panels = { $count ->
    [one] { $title }, a group of { $count } panel
   *[other] { $title }, a group of { $count } panels
}
# in bar, passed to why
ui-dock-views-new-group = New Group…
# in bar, passed to Some
ui-dock-views-a-group-with-a-name-and = Creates a group with a name and an icon, to keep panels in
# in more_button, passed to view
ui-dock-views-more-options = More Options
# in freeform_tag, passed to child
ui-dock-views-freeform = Freeform
# in dock, passed to lead
ui-dock-views-drag-kind-out-on-its-own = Drag { $kind } out to move it separately, or drag the icon on the bar to move them all
# in dock, passed to lead
ui-dock-views-drag-kind-onto-the-other-bar = Drag { $kind } onto the other bar, { $else }or onto the bottom of the view
# in dock
ui-dock-views-onto-a-panel-or-into-a = onto a panel or into a group,{" "}
# in dock, passed to head_button
ui-dock-views-edit-group = Edit Group…
# in dock, passed to side
ui-dock-views-hide-the-left-dock = Hide the Left Dock
# in dock, passed to side
ui-dock-views-hide-the-right-dock = Hide the Right Dock
# in dock, passed to side
ui-dock-views-hide-the-bottom-dock = Hide the Bottom Dock
# in dock, passed to child
ui-dock-views-title-is-empty-drag-a-panels = { $title } is empty. Drag a panel's icon or tab here, or onto { $title }'s icon. Drag a section out of another group by its header.
# in dock, passed to child
ui-dock-views-nothing-in-title-has-anything-to = The panels in { $title } do not apply here
# in bottom_zone, passed to child
ui-dock-views-dock-name-at-the-bottom = Dock { $name } at the bottom
# in layout_button, passed to view
ui-dock-views-layouts-switch-save-rename = Layouts: switch, save, rename
# in reset_button, passed to child
ui-dock-views-reset = Reset
# in reset_button
ui-dock-views-put-volastras-layout-back-as-it = Restores { -app }'s own layout
# in reset_button
ui-dock-views-volastras-layout-is-as-it-comes = { -app }'s own layout has not been changed
# in layout_reset_dialog
ui-dock-views-reset-volastras-layout = Reset { -app }'s layout?
# in layout_reset_dialog, passed to child
ui-dock-views-this-will-reset-all-changes-to = This will discard all your changes and restore the default. To keep your changes, create a new layout first.
# in layout_reset_dialog, passed to button
ui-dock-views-save-layout-as = Save Layout As…
# in layout_reset_dialog, passed to Some
ui-dock-views-esc = Esc
# in layout_menu, passed to child
ui-dock-views-layouts = Layouts
# in layout_menu, passed to note
ui-dock-views-current-keeps-it-esc-cancels = { $current } · ↵ applies it, Esc cancels
# in layout_menu, passed to rename
ui-dock-views-rename-current = Rename { $current }
# in layout_menu, passed to else
ui-dock-views-a-copy-of-current = A copy of { $current }
# in layout_menu
ui-dock-views-changes-are-saved-to-volastras-layout = Your changes are saved to { -app }'s layout as you make them.
# in layout_menu, passed to else
ui-dock-views-changes-are-saved-to-current-as = Your changes are saved to { $current } as you make them.
# in layout_menu
ui-dock-views-volastras-layout-cannot-be-renamed-or = { -app }'s layout cannot be renamed or deleted
# in layout_menu, passed to menu_row
ui-dock-views-rename-layout = Rename Layout…
# in layout_menu, passed to menu_row
ui-dock-views-delete-layout = Delete Layout
# in layout_menu, passed to child
ui-dock-views-icon-bars = Icon Bars
# in layout_menu, passed to note
ui-dock-views-off-each-side-dock-shows-its = When off, each side dock shows its panels as tabs. The bars appear while you drag.
# in layout_menu, passed to child
ui-dock-views-a-groups-panels = A group's panels
# in layout_menu, passed to new
ui-dock-views-an-island-each = An Island Each
# in layout_menu, passed to new
ui-dock-views-one-island = One Island
# in group_popover, passed to child
ui-dock-views-delete-group = Delete Group
# in group_popover, passed to else
ui-dock-views-create = Create
# in group_popover, passed to editing
ui-dock-views-edit-group-2 = Edit Group
# in group_popover, passed to else
ui-dock-views-new-group-2 = New Group
# in group_popover, passed to label
ui-dock-views-name = Name
# in group_popover, passed to label
ui-dock-views-icon = Icon
# in group_popover, passed to editing
ui-dock-views-delete-group-puts-its-panels-back = Delete Group moves its panels back to the bar as separate icons.
# in group_popover, passed to else. $id: left, right or bottom, the message's choice
ui-dock-views-it-goes-at-the-foot-of = Adds an empty group at the bottom of the { $id ->
    [left] left
    [right] right
   *[bottom] bottom
} bar. Drag panels onto its icon or into it.
