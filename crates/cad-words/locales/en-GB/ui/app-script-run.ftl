### Text of crates/cad-ui/src/app_script_run.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in what, passed to self
ui-app-script-run-run-script = Run Script
# in what, passed to self
ui-app-script-run-set-argument = Set Argument
# in what, passed to self
ui-app-script-run-build-to-here = Build to Here
# in run_script_command, passed to ok_or
ui-app-script-run-open-an-algorithmic-part-first = Open an algorithmic part first
# in run_script, passed to ok_or
ui-app-script-run-no-such-part = That part does not exist
# in run_script, passed to Err
ui-app-script-run-the-script-is-running-wait-for = The script is running. Wait until it finishes, or press Stop.
# in script_ran, passed to line
ui-app-script-run-line-l-message = Line { $l }: { $message }
# in stop_script, passed to ok_or
ui-app-script-run-no-script-is-running = No script is running
# in stop_script, passed to say
ui-app-script-run-stopping-the-script = Stopping the script
# in undo_typed, passed to say
ui-app-script-run-took-back-what-was-typed-since = The script was restored to its last run
# in new_algo, passed to Err
ui-app-script-run-this-engine-has-no-algorithmic-parts = Algorithmic parts are not available here
# in new_algo, passed to named
ui-app-script-run-creating-label = Creating { $label }
# in new_algo, passed to Failed
ui-app-script-run-new-algorithmic-part = New Algorithmic Part
# in status
ui-app-script-run-building-secs-s = Building… { $secs } s
# in status, passed to else
ui-app-script-run-building = Building…
# in status
ui-app-script-run-stop = Stop
# in status
ui-app-script-run-run-to-see-your-changes = Run the script to see your changes
# in status, passed to took
ui-app-script-run-built-in-took = Built in { $took }
# in status, passed to took
ui-app-script-run-built = Built
# in status, passed to line
ui-app-script-run-line-l-fails = Line { $l } fails
# in status, passed to line
ui-app-script-run-the-script-fails = The script fails
# in status, passed to map
ui-app-script-run-at-line-l = {" "}at line { $l }
# in status, passed to map
ui-app-script-run-after-took = {" "}after { $took }
# in view_tag, passed to built_to
ui-app-script-run-built-to-line-b = Built to line { $b }
# in view_tag, passed to built_to
ui-app-script-run-the-last-build = The last build
# in view_tag, passed to built_to
ui-app-script-run-nothing-built = Nothing built yet
# in view_tag
ui-app-script-run-built-to-the-start-build-all = Nothing built yet · Use Build All to build the part
# in view_tag
ui-app-script-run-built-to-line-l-build-all = Built up to line { $l } · Use Build All to build the rest
# in view_tag, passed to line
ui-app-script-run-built-to-line-l-fails = { $built_to } · Line { $l } failed
# in view_tag, passed to line
ui-app-script-run-built-to-the-script-fails = { $built_to } · The script failed
# in view_tag, passed to line
ui-app-script-run-built-to-stopped-at-line-l = { $built_to } · Stopped at line { $l }
# in view_tag, passed to line
ui-app-script-run-built-to-stopped = { $built_to } · stopped
# in status_item, passed to child
ui-app-script-run-algorithmic-part-bodies-bodies2 = Algorithmic part · { $bodies } { $bodies2 }
# in status
ui-app-script-run-stopped-at-after = Stopped{ $at }{ $after }
