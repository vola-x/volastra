### Text of crates/cad-ui/src/app_bar_custom.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in custom_tab_of, passed to ok_or_else
ui-app-bar-custom-no-command-bar-tab-id = The command bar tab { $id } does not exist
# in custom_tab_of, passed to ok_or_else
ui-app-bar-custom-no-command-bar-shows-just-now = There is no command bar open
# in bar_custom_command, passed to ok_or
ui-app-bar-custom-which-command = No command was given
# in bar_custom_command, passed to ok_or
ui-app-bar-custom-which-group = No group was given
# in bar_custom_command, passed to ok_or
ui-app-bar-custom-split-before-which-button = No button was given to split before
# in bar_custom_command, passed to ok_or
ui-app-bar-custom-move-the-group-where = No place was given for the group
# in bar_custom_command, passed to ok_or
ui-app-bar-custom-the-group-cannot-go-there = The group cannot be moved there
# in bar_custom_command, passed to ok_or
ui-app-bar-custom-no-such-group = That group does not exist
# in bar_custom_command, passed to ok_or
ui-app-bar-custom-open-a-part-an-assembly-or = Open a part, an assembly or a drawing first
# in bar_custom_command, passed to unwrap_or
ui-app-bar-custom-new-tab = New Tab
# in bar_custom_command, passed to ok_or
ui-app-bar-custom-where-to = No place was given
# in bar_custom_command, passed to Err
ui-app-bar-custom-your-own-tabs-are-deleted-not = Your own tabs can be deleted but not hidden
# in bar_custom_command, passed to Err
ui-app-bar-custom-one-tab-at-least-stays-shown = At least one tab must stay visible
# in bar_custom_command
ui-app-bar-custom-volastras-tabs-are-hidden-not-deleted = { -app }'s own tabs can be hidden but not deleted
# in bar_reset_tab
ui-app-bar-custom-your-own-tabs-have-no-layout = Only { -app }'s own tabs have a default layout. This tab is yours.
# in bar_move_tab, passed to ok_or
ui-app-bar-custom-that-tab-is-not-in-this = That tab is not in this row
# in bar_rename, passed to Err
ui-app-bar-custom-name-the-tab = Name the tab
# in bar_place, passed to ok_or
ui-app-bar-custom-it-cannot-go-there = This cannot be moved there
# in bar_remove, passed to ok_or_else
ui-app-bar-custom-command-is-not-on-the-tab = { $command } is not on the { $tab } tab
# in open_bar_tab_menu, passed to new
ui-app-bar-custom-rename-tab = Rename Tab
# in open_bar_tab_menu, passed to new
ui-app-bar-custom-duplicate-tab = Duplicate Tab
# in open_bar_tab_menu, passed to new
ui-app-bar-custom-delete-tab = Delete Tab…
# in open_bar_tab_menu, passed to new
ui-app-bar-custom-reset-tab-layout = Reset Tab Layout…
# in open_bar_tab_menu, passed to new
ui-app-bar-custom-hide-tab = Hide Tab
# in open_bar_row_menu, passed to new
ui-app-bar-custom-customise-command-bar = Customise Command Bar…
# in bar_custom_hint, passed to Some
ui-app-bar-custom-enter-confirms-esc-cancels = Enter confirms · Esc cancels
# in bar_custom_hint, passed to n
ui-app-bar-custom-type-to-search-the-commands-esc = Type to search the commands · Esc clears
# in bar_custom_hint, passed to n
ui-app-bar-custom-type-a-name-enter-keeps-it = Type a name · Enter applies it · Esc cancels
# in bar_custom_hint, passed to Some
ui-app-bar-custom-drag-buttons-along-the-bar-onto = Drag buttons along the bar, into the gap between groups, or off the bar · Enter applies the changes · Esc cancels
# in bar_custom_hint, passed to Some
ui-app-bar-custom-release-to-put-it-back = Release to put it back
# in bar_custom_hint
ui-app-bar-custom-release-here-to-put-it-back = Release here to put it back
# in bar_custom_hint
ui-app-bar-custom-release-to-put-it-here = Release to place it here
# in bar_custom_hint
ui-app-bar-custom-release-to-start-a-group-with = Release to start a new group with it
# in bar_custom_hint
ui-app-bar-custom-release-to-remove-it-from-tab = Release to remove it from { $tab_name }
# in bar_custom_hint, passed to from
ui-app-bar-custom-release-to-remove-it-from-this = Release to remove it from this tab
# in bar_custom_hint, passed to copy
ui-app-bar-custom-release-to-copy-it-to-the = Release to copy it to the end of { $tab_name }
# in bar_custom_hint, passed to else
ui-app-bar-custom-release-to-move-it-to-the = Release to move it to the end of { $tab_name } · Hold to open { $tab_name } · Hold ⌥ to copy
# in bar_custom_hint
ui-app-bar-custom-release-to-split-the-group-here = Release to split the group here
# in bar_custom_hint
ui-app-bar-custom-release-to-join-the-two-groups = Release to join the two groups
# in bar_custom_hint
ui-app-bar-custom-release-to-move-the-group-here = Release to move the group here
# in bar_custom_hint
ui-app-bar-custom-release-to-move-the-tab-here = Release to move the tab here
