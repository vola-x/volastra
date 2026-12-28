### Text of crates/cad-ui/src/pdm_moved.rs: the files an Add moves out of their folders.
### $place is where they go, the folders' names on disk ("Documents › the app › Added to the
### server"), and $folder a folder's name on disk: both stay as they are.

# in pdm_moving_said: said before an Add of one file; $name is the file's
ui-pdm-moved-once-added-name-is-moved-to = When { $name } is added, it is moved to { $place }. Open it from { -pdm } from then on. If its folder is shared or synced, it is moved for everyone.
# in pdm_moving_said: said before an Add of several files
ui-pdm-moved-once-added-these-count-files = When they are added, these { $count } files are moved to { $place }. Open them from { -pdm } from then on. If their folders are shared or synced, they are moved for everyone.
# in pdm_moved: a toast's title, a file that could not be moved
ui-pdm-moved-name-was-not-moved = { $name } was not moved
# in pdm_moved: under it; $why is the system's reason
ui-pdm-moved-it-is-in-imbrex-open-it = The file is now in { -pdm }. Open it from there instead of using this file. { $why }
