### Text of crates/cad-ui/src/shell.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in tab_of, passed to unwrap_or_else
ui-shell-organisation = Organisation
# in tab_of, passed to doc_tab
ui-shell-library = Library
# in title_bar, passed to doc_tab
ui-shell-start = Start
# in title_bar, passed to view
ui-shell-new = New
# in title_bar, passed to child
ui-shell-search-commands = Search commands
# in title_bar
ui-shell-toggle-left-dock = Toggle Left Dock
# in title_bar
ui-shell-toggle-tree = Toggle Tree
# in title_bar, passed to else
ui-shell-toggle-feature-tree = Toggle Feature Tree
# in title_bar
ui-shell-toggle-right-dock = Toggle Right Dock
# in title_bar
ui-shell-toggle-report = Toggle Report
# in title_bar, passed to else
ui-shell-toggle-properties = Toggle Properties
# in title_bar, passed to icon_button
ui-shell-toggle-bottom-dock = Toggle Bottom Dock
# in title_bar, passed to icon_button
ui-shell-settings = Settings
# in undo_buttons, passed to label
ui-shell-nothing-to-verb = There is nothing to { LOWER($verb) }
# in undo_buttons, passed to button
ui-shell-undo = Undo
# in undo_buttons, passed to button
ui-shell-redo = Redo
# in status_bar
ui-shell-working = Working…
# in status_bar
ui-shell-engine-stopped = Engine stopped
# in status_bar
ui-shell-engine-not-running = Engine not running
# in status_bar
ui-shell-what-you-ask-of-the-engine = The engine is starting. Your commands will run when it is ready.
# in status_bar
ui-shell-the-engine-stopped-volastra-is-starting = The engine stopped. { -app } is restarting it.
# in status_bar, passed to kernel_status
ui-shell-reason-restart-engine-starts-it-again = { $reason }. Use Restart Engine to start it again.
# in status_bar, passed to child
ui-shell-details = Details
# in status_bar, passed to view
ui-shell-the-documents-units-a-click-changes = The document's units. Click to change them.
# in toasts, passed to child
ui-shell-reveal-in-finder = Show in { -files-app }
# in drawing_status, passed to child
ui-shell-y-y = Y { $y }
# in sketch_status, passed to child
ui-shell-snap-d = Snap: { $d }
# in sketch_status, passed to child
ui-shell-x-p-y-p2 = x { $p }  y { $p2 }
# in hold_layer, passed to small_button
ui-shell-stop = Stop
# in stop_question, passed to button
ui-shell-keep-waiting = Keep Waiting
# in stop_question, passed to Some
ui-shell-esc = Esc
# in doc_tab, passed to view
ui-shell-close = Close
# in window_controls
ui-shell-restore = Restore
# in window_controls
ui-shell-maximise = Maximise
# in window_controls, passed to button
ui-shell-minimise = Minimise
# in drawing_status, passed to child
ui-shell-x-x = X { $x }
# in the undo and redo buttons' tooltip: the verb and the step it undoes or redoes ("Undo Extrude"). $verb: Undo or Redo; $step: the step's name
ui-shell-verb-step = { $verb } { $step }
