### Text of crates/cad-ui/src/app_import.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

ui-app-import-no-import-of-an-algorithmic-part = No algorithmic part is being imported
# in import_command, passed to Err
ui-app-import-which-body = No body was given
# in import_command, passed to Err
ui-app-import-make-a-body-of-each-solid = Makes a body from each solid or each part
# in import_start_command, passed to ok_or
ui-app-import-open-a-part-first = Open a part first
# in import_start_command, passed to Err
ui-app-import-import-makes-bodies-in-a-part = Import makes bodies in a part. Open a part first.
# in import_start_command, passed to Err
ui-app-import-this-engine-imports-step-files-only = Only STEP files can be imported here
# in import_start_command, passed to from
ui-app-import-import = Import
# in import_start_command, passed to from
ui-app-import-import-part = Import Part
# in import_start_command, passed to from
ui-app-import-import-algorithmic-part = Import Algorithmic Part
# in import_start_command, passed to Err
ui-app-import-import-from-other-it-takes-step = Unable to import from { $other }. Use "step", "cad", "algo" or "pdm".
# in import_start_command, passed to Err
ui-app-import-import-needs-a-file-here = Import needs the path of a file: {"{"}"path": "…"{"}"}
# in import_from_pdm_not
ui-app-import-sign-in-to-imbrex-first = Sign in to { -pdm } first
# in update_from_file_command, passed to Err
ui-app-import-wait-for-the-read-to-finish = Wait until the file has been read
# in update_from_file_command, passed to Err
ui-app-import-update-from-file-updates-an-import = Update from File only works on an Import
# in ask_for_file, passed to Err
ui-app-import-name-is-not-in-place-any = { $name } is no longer in { $place }. Give its new path: {"{"}"path": "…"{"}"}
# in ask_for_file, passed to say_status
ui-app-import-name-is-not-in-place-any-2 = { $name } is no longer in { $place }. Find it to continue.
# in start_import, passed to ok_or
ui-app-import-this-document-has-no-part = This document does not contain a part
# in start_import, passed to map_err
ui-app-import-path-could-not-be-found = { $path } could not be found
# in name_import, passed to number
ui-app-import-title-v-n = { $title } v{ $n }
# in with_import, passed to Err
ui-app-import-no-import-is-running = Import is not open
# in edit_import_argument, passed to ok_or
ui-app-import-which-argument = No argument was given
# in edit_import_argument, passed to ok_or_else
ui-app-import-its-part-has-no-argument-name = This component does not have an argument called { $name }
# in edit_import_argument, passed to Err
ui-app-import-label-is-picked-not-typed = { $label } must be selected, not typed
# in set_import_argument, passed to ok_or
ui-app-import-import-set-argument-needs-a-value = import.set_argument needs a value
# in import_to_update, passed to Err
ui-app-import-this-part-has-no-import-to = This part does not contain an Import to update
# in import_to_update, passed to Err
ui-app-import-select-the-import-to-update = Select the Import to update
# in listed, passed to names
ui-app-import-join-and-last = { $join } and { $last }
# in made_by_line
ui-app-import-label-made-by-label2-shift-click = { $label }, made by { $label2 } · Shift-click to add
# in part_line, passed to Some
ui-app-import-failed-failed-the-rest-built = { $failed } failed · The others were built
# in part_line, passed to unwrap_or_else
ui-app-import-the-start = the start
# in part_line, passed to Some
ui-app-import-rolled-back-to-tip-left-verb = Rolled back to { $tip }. { $left } { $n ->
    [one] is not built until you move the bar below it
   *[other] are not built until you move the bar below them
}.
# in made_by_line, passed to push_str
ui-app-import-label-is-struck-through-by-removes = {" "}· { $label } is struck through because { $by } removes it
# in made_by_line, passed to push_str
ui-app-import-names-are-struck-through-later-features = {" "}· { $names } are struck through because later features remove them
