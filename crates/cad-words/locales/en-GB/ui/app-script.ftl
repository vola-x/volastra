### Text of crates/cad-ui/src/app_script.rs, moved unchanged: what a
### script changed, in the status bar. The Terminal's own answers stay English. $label is
### the document's name, $what the names of what changed, as the document keeps them.

# in script_says: the status bar's line, who asked and what it did
ui-app-script-who-did = { $who }: { $did }
# in script_says: who asked, when no agent did
ui-app-script-script = Script
# in script_did
ui-app-script-saved = saved { $label }
# in script_did: $file is the file's name
ui-app-script-exported-from = exported { $file } from { $label }
# in script_did: $step is the undo step's name
ui-app-script-undid-in = undid { $step } in { $label }
# in script_did: $step is the undo step's name
ui-app-script-redid-in = redid { $step } in { $label }
# in script_did: an algorithmic part's script changed, and how its run came out ($came)
ui-app-script-its-script-changed = { $label }'s script changed: { $came }
# in script_did: an algorithmic part's arguments changed, and how its run came out ($came)
ui-app-script-its-arguments-changed = { $label }'s arguments changed: { $came }
# in script_did: how a run came out
ui-app-script-it-fails-at-line = it fails at line { $line }
# in script_did: how a run came out
ui-app-script-it-fails = it failed
# in script_did: how a run came out
ui-app-script-it-was-stopped = it was stopped
# in script_did: how a run came out
ui-app-script-it-builds = built
# in script_did: a merge finished, $branch the branch merged
ui-app-script-merged-into = { $branch } merged into { $label }
# in script_did: $command is the command's title
ui-app-script-command-in = { $command } in { $label }
# in script_did
ui-app-script-added-to = { $what } added to { $label }
# in script_did
ui-app-script-deleted-from = { $what } deleted from { $label }
# in script_did
ui-app-script-set-in = { $what } set in { $label }
# in script_did
ui-app-script-hidden-in = { $what } hidden in { $label }
# in script_did
ui-app-script-shown-in = { $what } shown in { $label }
# in script_did: unsuppressed
ui-app-script-put-back-in = { $what } unsuppressed in { $label }
# in script_did
ui-app-script-suppressed-in = { $what } suppressed in { $label }
# in script_did
ui-app-script-renamed-in = { $what } renamed in { $label }
# in script_did
ui-app-script-moved-in = { $what } moved in { $label }
# in script_did: a component no longer fixed
ui-app-script-floats-in = { $what } floats in { $label }
# in script_did: a component fixed
ui-app-script-fixed-in = { $what } fixed in { $label }
# in script_did
ui-app-script-rollback-bar-moved-in = rollback bar moved in { $label }
# in script_did
ui-app-script-display-state-updated-in = display state updated in { $label }
# in script_did
ui-app-script-changed-in = { $what } changed in { $label }
# in script_did: nothing named changed
ui-app-script-label-changed = { $label } changed
# in shown_said: what a Show or Hide changed, where it is a sketch's curves
ui-app-script-count-curves = { $count ->
    [one] 1 curve
   *[other] { $count } curves
}
