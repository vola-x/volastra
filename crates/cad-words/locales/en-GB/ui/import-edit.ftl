### Text of crates/cad-ui/src/import_edit.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in progress_line
ui-import-edit-reading-name = Reading { $name }…
# in progress_line
ui-import-edit-loading-bodies-done-of-total = Loading bodies… { $done } of { $total }
# in count_line, passed to progress
ui-import-edit-done-of-total = { $done } of { $total }
# in count_line, passed to progress
ui-import-edit-ticked-of-count = { $ticked } of { $count }
# in more_line, passed to Some
ui-import-edit-done-more-to-read = { $done } more to read
# in hint, passed to editing
ui-import-edit-editing-label = Editing { $label }
# in hint, passed to editing
ui-import-edit-import = Import
# in hint
ui-import-edit-who-reading-name-each-body-shows = { $who }: reading { $name } · Each body appears when it is ready
# in hint
ui-import-edit-reading-k-stops = { $reading } · { $k } stops
# in hint, passed to downstream
ui-import-edit-the-features-after-it-rebuild-on = later features rebuild when you click OK
# in hint, passed to else
ui-import-edit-ok-keeps-it = { $ok } applies it
# in hint
ui-import-edit-count-in-name-untick-one-here = { $count } in { $name } · Untick a body here or click it in the view
# in hint
ui-import-edit-off-unticked-drawn-faint = { $off } unticked, drawn faint
# in hint
ui-import-edit-n-bodies-unticked-drawn-faint = { $n } unticked bodies are shown faint
# in hint, passed to downstream
ui-import-edit-the-features-after-it-wait-until = later features wait until you click OK
# in hint, passed to else
ui-import-edit-ok-imports-them = { $ok } imports them
# in said, passed to push
ui-import-edit-count-new = { $count } new
# in said, passed to push
ui-import-edit-count-renamed = { $count } renamed
# in said, passed to push
ui-import-edit-count-gone = { $count } missing
# in said, passed to String
ui-import-edit-updated-from-file-join = Updated from file: { $join }
# in said: $said is the line so far
ui-import-edit-said-count-to-pick-again = { $said }, { $count } to select again
# in said: $said is the line so far
ui-import-edit-said-references-found = { $said }; { $references } found
# in hint: an Import's status bar line. $who: "Import" or "Editing Import1"; $what: what the panel says of its bodies or its update; $then: what OK does next
ui-import-edit-who-what-then = { $who }: { $what } · { $then }
