### Text of crates/cad-ui/src/app_assembly_states.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

ui-app-assembly-states-show-parts-display-state = Show Part's Display State
ui-app-assembly-states-finish-as-the-part = Use the Part's Finish
# in change_assembly_states, passed to ok_or
ui-app-assembly-states-open-an-assembly-first = Open an assembly first
# in set_component_state, passed to Err
ui-app-assembly-states-select-a-component-first = Select a component first
# in set_component_state, passed to ok_or
ui-app-assembly-states-which-display-state = No display state was given
# in set_component_state, passed to ok_or
ui-app-assembly-states-that-component-is-gone = That component no longer exists
# in set_component_state, passed to ok_or_else
ui-app-assembly-states-label-has-no-display-states-to = { $label } does not have any display states
# in set_component_state, passed to ok_or_else
ui-app-assembly-states-label-has-no-such-display-state = That display state does not exist in { $label }
# in set_component_state, passed to ok_or
ui-app-assembly-states-no-such-display-state = That display state does not exist
# in set_component_finish, passed to Err
ui-app-assembly-states-there-is-no-finish-called-f = The finish { $f } does not exist
# in set_component_finish
ui-app-assembly-states-apply-f = Apply { $f }
# in set_component_finish
ui-app-assembly-states-apply-raw = Apply Raw
# in show_assembly_state, passed to dropped
ui-app-assembly-states-name-shows = Now showing { $name }
# in show_assembly_state, passed to dropped
ui-app-assembly-states-name-shows-the-n-changes-to = { $n ->
    [1] Now showing { $name }. Your change to { $was } was discarded. Use Undo to bring it back.
   *[other] Now showing { $name }. Your { $n } changes to { $was } were discarded. Use Undo to bring them back.
}
# in update_assembly_state, passed to Err
ui-app-assembly-states-name-is-not-showing = { $name } is not the current display state
