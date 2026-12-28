### Text of crates/cad-ui/src/drawing_files.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in save_drawing, passed to Err
ui-drawing-files-new-sheet-template-makes-a-copy = To make a copy of this template, use New Sheet Template… and start from this one
# in save_drawing, passed to Err
ui-drawing-files-that-drawing-is-not-open = That drawing is not open
# in save_drawing, passed to say_status
ui-drawing-files-save-name-first-a-drawing-finds = Save { $name } first. A drawing links to the files of its parts.
# in save_drawing, passed to say_status
ui-drawing-files-saving-a-copy-as-path = Saving a copy as { $path }…
# in save_drawing, passed to say_status
ui-drawing-files-saving-path = Saving { $path }…
# in apply_drawing_file, passed to toast_failure
ui-drawing-files-path-could-not-be-read = { $path } could not be read
# in apply_drawing_file
ui-drawing-files-its-drawing-is-not-one-this = This drawing could not be read. It may be damaged, or from a newer version of { -app }.
# in apply_drawing_file, passed to toast
ui-drawing-files-path-has-no-drawing-in-it = { $path } does not contain a drawing
# in apply_drawing_file, passed to path
ui-drawing-files-p-is-not-in-home-relative = { $p } is not in { $home_relative }
# in apply_drawing_file, passed to path
ui-drawing-files-label-was-never-saved = { $label } was never saved
# in apply_drawing_file, passed to say_status
ui-drawing-files-opened-name = Opened { $name }
# in apply_drawing_file, passed to else
ui-drawing-files-join-its-views-wait-for-it = { $join }. Use Locate in the Models tab to show its views.
# in apply_drawing_file, passed to toast
ui-drawing-files-name-a-part-was-not-found = { $name }: a part was not found
# in apply_drawing_file, passed to say_status
ui-drawing-files-opened-name-but-join = Opened { $name }, but { $join }
# in add_model_from_file, passed to Err
ui-drawing-files-open-a-drawing-first = Open a drawing first
# in add_model_from_file, passed to Err
ui-drawing-files-add-model-from-a-file-needs = Add Model from a file needs its path: {"{"}"path": "…"{"}"}
# in add_model_from_file, passed to Err
ui-drawing-files-label-is-already-in-this-drawing = { $label } is already in this drawing
# in run_add_model, passed to ok_or
ui-drawing-files-no-add-model = there is no Add Model
# in locate_model, passed to ok_or
ui-drawing-files-which-model = No model was given
# in locate_model, passed to Err
ui-drawing-files-no-such-model = That model does not exist
# in open_view_model, passed to ok_or
ui-drawing-files-select-a-view-to-open-what = Select a view to open the part or assembly it shows
# in open_view_model, passed to ok_or
ui-drawing-files-that-view-is-gone = That view no longer exists
