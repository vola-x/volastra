### Text of crates/cad-ui/src/logging.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in label, passed to self
ui-logging-error = Error
# in label, passed to self
ui-logging-warning = Warning
# in label, passed to self
ui-logging-info = Info
# in label, passed to self
ui-logging-debug = Debug
# in label, passed to self
ui-logging-trace = Trace
# in init
ui-logging-volastra-cad-brand-pid-id = { -app } { $cad_brand } (pid { $id })
# in init, passed to record
ui-logging-who-started = { $who } started
ui-logging-told-of-the-stop-above-at = the user was told about this crash at the next start
# in panic_caught
ui-logging-what-caught-and-volastra-went-on = { $what } failed, and { -app } kept running
# in note, passed to bytes
ui-logging-nothing-logged-yet = Nothing logged yet
# in note, passed to bytes
ui-logging-b-bytes = { $b } bytes
# in note, passed to String
ui-logging-size-at-max-bytes-mb-it = { $size }. When it reaches { $max_bytes } MB, a new log is started and the previous one is kept.
# in panic_record, passed to unwrap_or
ui-logging-no-message = (no message)
# in panic_record, passed to map
ui-logging-at-file-line-column = {" "}at { $file }:{ $line }:{ $column }
# in panic_record, passed to record
ui-logging-thread-unnamed-panicked-place-message-backtrace = thread '{ $unnamed }' panicked{ $place }: { $message }{"\u000A"}{ $backtrace }
