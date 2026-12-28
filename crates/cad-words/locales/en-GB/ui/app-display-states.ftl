### Text of crates/cad-ui/src/app_display_states.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

ui-app-display-states-new-display-state = New Display State
ui-app-display-states-update-display-state = Update Display State
ui-app-display-states-rename-display-state = Rename Display State
ui-app-display-states-duplicate-display-state = Duplicate Display State
ui-app-display-states-delete-display-state = Delete Display State
ui-app-display-states-make-the-default-display-state = Make the Default Display State
# in state_arg, passed to ok_or_else
ui-app-display-states-no-such-display-state = That display state does not exist
# in new_name, passed to Err
ui-app-display-states-there-is-already-a-display-state = { $n } already exists
# in display_state_command, passed to Err
ui-app-display-states-open-a-part-first = Open a part first
# in show_display_state, passed to dropped
ui-app-display-states-name-shows = Now showing { $name }
# in show_display_state, passed to dropped
ui-app-display-states-name-shows-the-n-changes-to = { $n ->
    [1] Now showing { $name }. Your change to { $was } was discarded. Use Undo to bring it back.
   *[other] Now showing { $name }. Your { $n } changes to { $was } were discarded. Use Undo to bring them back.
}
# in update_display_state, passed to Err
ui-app-display-states-name-is-not-showing = { $name } is not the current display state
# in rename_state, passed to Err
ui-app-display-states-there-is-already-a-display-state-2 = { $name } already exists
# in commit_state_name
ui-app-display-states-there-is-already-a-display-state-3 = { $text } already exists
# in apply_finish_in_state
ui-app-display-states-apply-unwrap-or = Apply { $unwrap_or }
# in apply_finish_in_state, passed to unwrap_or
ui-app-display-states-raw = Raw
# in changes, passed to n
ui-app-display-states-n-changes = { $n ->
    [one] { $n } change
   *[other] { $n } changes
}
