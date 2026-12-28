### Text of crates/cad-ui/src/files.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in extensions_said, passed to String
ui-files-part-assembly-drawing-and-algo = {"."}{ $part }, .{ $assembly }, .{ $drawing } and .{ $algo }
# in retired_words, passed to String
ui-files-path-was-saved-by-an-earlier = { $path } was saved by an earlier version of { -app } and cannot be opened. This version opens { $extensions_said } files.
# in freecad_words
ui-files-open-path-first = Unable to use { $path } here. Open it and save it first, then use the saved file.
# in saves_not_words, passed to String
ui-files-this-engine-saves-extensions-said-files = Files are saved as { $extensions_said }. Name the file { $kind }.
# in title
ui-files-one-is-already-there = { $one } already exists
# in title
ui-files-first-and-count-more-are-already = { $count ->
    [one] { $first } and { $count } more file already exist
   *[other] { $first } and { $count } more files already exist
}
# in title
ui-files-the-file-is-already-there = A file with that name already exists
# in title, passed to over. $opened: saved or opened, the message's choice
ui-files-path-changed-on-disk-since-you = { $path } was changed by another program after you { $opened ->
    [saved] saved
   *[opened] opened
} it
# in sentence
ui-files-in-place-replace-writes-over-them = In { $place }. Replace overwrites { $n ->
    [one] it
   *[other] them
}. Use Save As… to choose another place.
# in sentence
ui-files-another-program-or-another-volastra-wrote = Another program or another { -app } window has changed this file. Replace overwrites those changes, and Save As… keeps both.
ui-files-nothing-can-be-saved-while-the = Nothing can be saved while the engine is not running
# in made_elsewhere_note: a toast's title, as another program's file opens. $total: the features the file has
ui-files-failed-to-process-features = { $total ->
    [one] Failed to process 1 of 1 feature
   *[other] Failed to process { $failed } of { $total } features
}
# in made_elsewhere_note: under that title
ui-files-feature-geometry-was-imported-but = Feature geometry was imported, but it is not editable.
# in made_elsewhere_note: under that title, where some of those features are not in the part at all
ui-files-some-feature-geometry-was-imported = Some feature geometry was imported, but it is not editable. The rest was not imported.
# in made_elsewhere_note: under that title, where none of those features are in the part. $n: how many
ui-files-geometry-was-not-imported = { $n ->
    [one] The feature's geometry was not imported.
   *[other] The features' geometry was not imported.
}
# in made_elsewhere_note: a toast's title, where a body does not have the shape it has in the file
ui-files-some-bodies-may-be-wrong = Some bodies in { $file } may be wrong
# in made_elsewhere_note: under that title, over the Details button
ui-files-check-the-bodies-listed = Some shapes do not match the original file. Check the bodies listed in Details.
# in made_elsewhere_note: a line of the Details
ui-files-body-does-not-match = { $body }: the shape does not match the original file
# in made_elsewhere_note: a line of the Details. $row: its name in the tree; $step: its name in the file
ui-files-row-step-why = { $row } (“{ $step }” in the original file): { $why }
# in made_elsewhere_note: a line of the Details, for a feature that is not in the part. $why: "it has no effect on the part"
ui-files-step-not-imported-because = { $step }: not imported, because { $why }
# in made_elsewhere_note: a toast's title, or a line of its Details
ui-files-failed-to-import-relations = { $n ->
    [one] Failed to import 1 sketch relation or dimension
   *[other] Failed to import { $n } sketch relations or dimensions
}
# in made_elsewhere_note: under that title
ui-files-sketch-geometry-is-correct-but = The sketch geometry is correct, but parts of it may be free to move.
# in made_elsewhere_note: a toast's title, or a line of its Details
ui-files-failed-to-import-linked-copies = { $n ->
    [one] Failed to import 1 linked copy
   *[other] Failed to import { $n } linked copies
}
# in made_elsewhere_note: under that title
ui-files-some-linked-copies-are-not = Some types of linked copy are not supported.
# in made_elsewhere_note: a line of the Details: a part, a joint or a feature by name, and why it was not imported or is not editable
ui-files-name-why = { $name }: { $why }
# in made_elsewhere_note: a toast's title, or a line of its Details, as another program's assembly opens
ui-files-failed-to-import-parts = { $n ->
    [one] Failed to import 1 part
   *[other] Failed to import { $n } parts
}
# in made_elsewhere_note: under that title
ui-files-the-other-parts-are-in-place = The other parts are in their original positions.
# in made_elsewhere_note: a toast's title, or a line of its Details. $total: the joints the file has
ui-files-failed-to-import-joints = { $total ->
    [one] Failed to import 1 of 1 joint
   *[other] Failed to import { $failed } of { $total } joints
}
# in made_elsewhere_note: under that title
ui-files-parts-are-in-place-but-some = Parts are in their original positions, but some can move more freely.
# in made_elsewhere_note: a toast's title, or a line of its Details, for an assembly made with a FreeCAD add-on
ui-files-constraints-were-not-imported = The constraints in { $file } were not imported
# in made_elsewhere_note: under that title
ui-files-parts-are-in-place-but-free = Parts are in their original positions, but can move freely.
# in made_elsewhere_note: a toast's title, or a line of its Details
ui-files-parts-are-geometry-only = { $n ->
    [one] Only the geometry of 1 part was imported
   *[other] Only the geometry of { $n } parts was imported
}
# in made_elsewhere_note: under that title
ui-files-they-have-no-features = { $n ->
    [one] This part has no features to edit.
   *[other] These parts have no features to edit.
}
# in partly_read_note
ui-files-not-all-of-file-could-be = Some of { $file } could not be read
# in partly_read_note
ui-files-something-in-it-did-not-come = Some of the file could not be loaded. Check the model before you save over the file.
# in locate_file, passed to Err
ui-files-locate-needs-a-path-here = Locate needs a path: {"{"}"path": "…"{"}"}
# in file_command, passed to unwrap_or
ui-files-save = Save
# in file_command
ui-files-open = Open
# in file_command, passed to say_with_detail
ui-files-the-panel-panel-did-not-open = The { $panel } window could not be opened by macOS. Try again.
# in file_command, passed to Err
ui-files-recent-shows-all-computer-or-pdm = Recent must be all, computer or pdm, not { $which }
# in file_command, passed to say_status
ui-files-there-are-no-recent-files = There are no recent files
# in file_command, passed to Err
ui-files-open-a-part-or-a-drawing = Open a part or a drawing to save it
# in file_command, passed to Err
ui-files-what-was-not-saved-e = { $what } was not saved: { $e }
# in file_command, passed to unwrap_or
ui-files-a-toast = A toast
# in file_command, passed to Err
ui-files-nothing-to-save = There is nothing to save
# in window_title, passed to edited
ui-files-name-edited = { $name } — Edited
# in open_command, passed to Err
ui-files-open-needs-a-path-here = Open needs a path: {"{"}"path": "…"{"}"}
# in open_path
ui-files-path-could-not-be-opened-it = { $path } could not be opened. It is not at { $to_string }, and may have been moved or deleted.
# in open_path, passed to toast
ui-files-not-found = Not found
# in open_path, passed to say_status
ui-files-opening-path = Opening { $path }…
# in push_part_tab, passed to set
ui-files-reading-path = Reading { $path }
# in stop_reading, passed to engine
ui-files-not-sent-to-an-engine-yet = it has not been sent to an engine yet
# in stop_reading, passed to engine
ui-files-read-in-the-first-engine-which = it is being read by the main engine, which must keep running
# in stop_reading, passed to engine
ui-files-its-engine-holds-other-documents = its engine has other documents open
# in stop_reading, passed to engine
ui-files-its-engine-has-stopped-already = its engine has already stopped
# in open_refused, passed to toast
ui-files-name-could-not-be-opened = { $name } could not be opened
# in open_refused, passed to say_status
ui-files-name-could-not-be-opened-message = { $name } could not be opened: { $message }
# in import_step, passed to say_status
ui-files-importing-path = Importing { $path }…
# in import_step, passed to unwrap_or_else
ui-files-imported = Imported
# in import_step, passed to named
ui-files-importing-path-2 = Importing { $path }
# in import_step, passed to OpenFailed
ui-files-path-could-not-be-read-as = { $path } could not be read as STEP
# in apply_part_file, passed to say_status
ui-files-recovered-label = Recovered { $label }
# in apply_part_file, passed to say_status
ui-files-opened-label = Opened { $label }
# in apply_part_file, passed to say_status
ui-files-opened-path = Opened { $path }
# in apply_file, passed to Failed
ui-files-close-label = Close { $label }
# in apply_file, passed to say_status
ui-files-the-copy-was-not-saved-why = The copy was not saved: { $why }
# in apply_file, passed to say_status
ui-files-saved-a-copy-as-path-this = Saved a copy as { $path }. This tab still has the original item open.
# in apply_file, passed to toast
ui-files-path-could-not-be-opened = { $path } could not be opened
# in apply_file, passed to say_status
ui-files-path-could-not-be-opened-message = { $path } could not be opened: { $message }
# in apply_file, passed to toast
ui-files-what-was-not-saved = { $what } was not saved
# in apply_file, passed to say_status
ui-files-what-was-not-saved-message = { $what } was not saved: { $message }
# in target_place
ui-files-not-saved-yet = Not saved yet
# in save_into_pdm_refused
ui-files-only-imbrex-writes-in-that-folder = Unable to save to this folder. Use Commit to keep your changes in { -pdm }.
# in save_onto_open_refused
ui-files-path-is-open-in-another-tab = { $path } is open in another tab. Use another name, or close that tab first.
# in replace_answer, passed to say_status
ui-files-target-was-not-saved = { $target } was not saved
# in harness_touch_file, passed to ok_or
ui-files-debug-touch-file-needs-a-path = debug.touch_file needs a path
# in harness_touch_file, passed to Err
ui-files-path-is-not-a-scratch-file = { $path } is not a scratch file
# in save_target_over, passed to say_status
ui-files-target-changed-on-disk = { $target } changed on disk
# in ask_save_as, passed to Err
ui-files-save-as-needs-a-path-here = Save As needs a path: {"{"}"path": "…"{"}"}
# in save_part, passed to Err
ui-files-that-part-is-not-open = That part is not open
# in save_part, passed to say_status
ui-files-saving-a-copy-as-to = Saving a copy as { $to }…
# in save_part, passed to say_status
ui-files-saving-shown = Saving { $shown }…
# in saved, passed to say_status
ui-files-saved-target = Saved { $target }
# in saved, passed to say_status
ui-files-saved-p = Saved { $p }
# in run_close, passed to ok_or
ui-files-no-close = there is no Close
# in save_cancelled
ui-files-not-sent-to-imbrex-its-part = Not sent to { -pdm }, because its part was not saved
# in apply_file, passed to say_status: Save a Copy done
ui-files-saved-a-copy-as-path = Saved a copy as { $path }
# in open_path_as: a file opened unseen (to copy it) that is a STEP file or a sheet template; $name is the file's
ui-files-name-is-not-a-part-or = { $name } is not a part or an assembly
# in run_file_command: a script's Save a Copy of something that is not a part or an assembly, or with no path
ui-files-a-copy-is-of-a-part = Save a Copy needs a part or an assembly, and a path
