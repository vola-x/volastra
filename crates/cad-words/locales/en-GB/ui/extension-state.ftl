### Text of crates/cad-ui/src/extension_state.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in runs_in_words
ui-extension-state-name-is-running = { $name } is running
# in runs_in_words
ui-extension-state-name-is-waiting-to-run = { $name } is waiting to run
# in runs_in_words
ui-extension-state-name-and-n-more-are-running = { $name } and { $n } more are running
# in mass_answer, passed to Some
ui-extension-state-label-is-a-surface-it-has = { $label } is a surface. It does not have a thickness, so it does not have a mass.
# in mass_answer, passed to Some
ui-extension-state-label-has-no-material = { $label } does not have a material
# in mass_answer, passed to Some
ui-extension-state-name-is-not-in-the-material = { $name } is not in the material library
# in node_menu, passed to new
ui-extension-state-run = Run
# in node_menu, passed to new
ui-extension-state-stop = Stop
# in node_menu, passed to new
ui-extension-state-dont-run = Don't Run
# in node_menu, passed to new
ui-extension-state-rename = Rename
# in node_menu, passed to new
ui-extension-state-delete = Delete
# in open_ext_tab, passed to ok_or_else
ui-extension-state-no-extension-extension = There is no extension { $extension }
# in open_ext_tab, passed to ok_or_else
ui-extension-state-name-has-no-mode = { $name } does not have { $mode }
# in open_ext_tab, passed to ok_or_else
ui-extension-state-open-a-part-to-start-a = Open a part to start a { $title }
# in open_ext_tab, passed to Err
ui-extension-state-a-title-reads-a-part-not = { $title } only works on a part, not an assembly
# in extensions_tick, passed to say_status
ui-extension-state-the-extensions-answer-could-not-be = The extension's response could not be read. Restart it if this keeps happening.
# in ask_ext_mass, passed to respond_error
ui-extension-state-no-such-tab = That tab does not exist
# in ask_ext_mass, passed to respond_error
ui-extension-state-the-part-is-closed = The part is closed
# in ask_ext_mass
ui-extension-state-engine-name-stopped-and-is-opening = { $engine_name } stopped and is opening the part again. Try again in a moment.
# in answer_ext_mass, passed to respond_error
ui-extension-state-the-tab-is-closed = The tab is closed
# in ext_message, passed to respond_error
ui-extension-state-volastra-does-not-know-name = { -app } does not have a command called `{ $name }`
# in ext_verb, passed to Err
ui-extension-state-no-extension-tab-is-showing = No extension tab is open
# in ext_verb, passed to Err
ui-extension-state-select-what-to-run-first = Select something to run first
# in ext_verb, passed to Err
ui-extension-state-nothing-selected-that-can-be-deleted = Select something that can be deleted
# in ext_verb, passed to Err
ui-extension-state-nothing-selected-that-can-be-renamed = Select something that can be renamed
# in ext_verb, passed to New
ui-extension-state-nothing-to-make-here = There is nothing to create here
# in ext_verb, passed to else
ui-extension-state-add-what-a-kind = No type was given to add
# in ext_select, passed to Err
ui-extension-state-no-such-row = That row does not exist
# in extension_command, passed to Err
ui-extension-state-clone-is-not-running-start-again = { $clone } is not running. Use Start Again first.
# in extension_command, passed to Err
ui-extension-state-no-row-i = There is no row { $i }
# in extension_command, passed to Err
ui-extension-state-extension-select-needs-a-node-or = extension.select needs a node or a row
# in extension_command, passed to unwrap_or_else
ui-extension-state-label-is-not-here-yet = { $label } is not available yet
# in extension_command, passed to Err
ui-extension-state-extension-input-needs-an-id = extension.input needs an id
# in extension_command, passed to Err
ui-extension-state-extension-edit-needs-an-id = extension.edit needs an id
# in extension_command, passed to Err
ui-extension-state-no-field-field-here = There is no field { $field } here
# in extension_command, passed to Err
ui-extension-state-extension-pick-needs-a-body = extension.pick needs a body
# in extension_command, passed to Err
ui-extension-state-nothing-here-takes-a-click-on = That body cannot be selected here
# in extension_command, passed to Err
ui-extension-state-which-matcap = No matcap was given
# in extension_command, passed to Err
ui-extension-state-save-is-not-available-here = Save is not available here
# in extension_command, passed to Err
ui-extension-state-nothing-to-id-here-undo-works = There is nothing to { $id } here. Changes to the part can be undone in the part's tab.
# in runs
ui-extension-state-label-in-label2 = { $label } in { $label2 }
