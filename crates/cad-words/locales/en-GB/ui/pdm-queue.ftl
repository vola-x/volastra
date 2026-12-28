### Text of crates/cad-ui/src/pdm_queue.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in draw_pictures, passed to ok_or
ui-pdm-queue-not-a-picture = Not a picture
# in kind_word, passed to k
ui-pdm-queue-step = STEP
# in kind_word, passed to k
ui-pdm-queue-pdf = PDF
# in kind_word, passed to k
ui-pdm-queue-dxf = DXF
# in kind_word, passed to k
ui-pdm-queue-thumbnail = Thumbnail
# in kind_word, passed to k
ui-pdm-queue-picture = Picture
# in kind_word, passed to k
ui-pdm-queue-geometry = Geometry
# in kind_word, passed to k
ui-pdm-queue-other = Other
# in output_word
ui-pdm-queue-its-defaults = its default values
# in harness_queue, passed to Err
ui-pdm-queue-no-outputs-listed-release-something-first = There are no files to create. Release something first.
# in queue_retry, passed to Err
ui-pdm-queue-nothing-failed-to-retry = There is nothing to retry
# in queue_save, passed to ok_or
ui-pdm-queue-that-output-is-not-known-here = That file is not in the list on this computer
# in queue_save, passed to ok_or
ui-pdm-queue-which-output = No file was given
# in queue_save, passed to Err
ui-pdm-queue-none-of-its-files-is-made = None of its files have been created yet
# in queue_save, passed to ok_or
ui-pdm-queue-it-is-not-made-yet = This file has not been created yet
# in queue_save, passed to Protocol
ui-pdm-queue-where-to-save-name-was-not = The folder to save { $name } in could not be found: { $e }
# in queue_save
ui-pdm-queue-saved-dst = Saved { $dst }
# in queue_save, passed to else
ui-pdm-queue-saved-n-files = Saved { $n } files
# in queue_save_folder, passed to unwrap_or_else
ui-pdm-queue-item = Item
# in queue_save_folder, passed to unwrap_or_else
ui-pdm-queue-released = Released
# in queue_make_tick, passed to queue_fail
ui-pdm-queue-it-took-too-long-to-open = The model took too long to open
# in queue_make_tick, passed to ok_or_else
ui-pdm-queue-the-drawing-has-no-sheet = The drawing does not have a sheet
# in queue_make_tick, passed to queue_fail
ui-pdm-queue-the-version-has-no-such-configuration = The version does not have that configuration
# in queue_make_tick, passed to queue_fail
ui-pdm-queue-there-is-nothing-to-draw-it = There are no bodies to draw
# in queue_sheets, passed to Err
ui-pdm-queue-not-a-drawings-sheets = Not a drawing's sheets
# in queue_fetched, passed to line
ui-pdm-queue-its-script-fails-at-line-l = its script failed at line { $l }: { $trim_end_matches }
# in queue_fetched, passed to line
ui-pdm-queue-its-script-fails-trim-end-matches = its script failed: { $trim_end_matches }
# in queue_fetched, passed to queue_fail
ui-pdm-queue-it-names-no-configuration = No configuration was given
# in queue_fetched
ui-pdm-queue-and-n-more-features = { $n ->
    [1] {" "}(and one more feature)
   *[other] {" "}(and { $n } more features)
}
# in queue_fetched, passed to Err
ui-pdm-queue-join-could-not-be-found-so = { $join } could not be found, so the STEP file would be incomplete
# in queue_fetched
ui-pdm-queue-this-volastra-cannot-make-that-output = This version of { -app } cannot create that kind of file
# in queue_upload, passed to queue_fail
ui-pdm-queue-its-release-is-not-known-here = The release has not loaded yet
