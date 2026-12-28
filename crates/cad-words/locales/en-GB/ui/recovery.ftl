### Text of crates/cad-ui/src/recovery.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in title
ui-recovery-what-was-not-saved-the-engine = { $what } was not saved, because the engine stopped while saving it
# in title, passed to self
ui-recovery-task-stopped-the-engine = { $task } stopped the engine
# passed to StopQuestion
ui-recovery-stop-restarts-the-engine = Stop restarts the engine
# in sentence
ui-recovery-the-part-opens-again-as-it = The part will open again as it is now.
# in sentence
ui-recovery-changes-to-label-since-its-autosave = Changes to { $label } since its autosave { $at } have been lost.
# in sentence
ui-recovery-changes-to-label-since-it-was = Changes to { $label } since it was saved { $at } have been lost.
# in sentence
ui-recovery-changes-to-label-since-it-was-2 = Changes to { $label } since it was last saved have been lost.
# in sentence
ui-recovery-changes-to-label-since-it-was-3 = Changes to { $label } since it was imported have been lost.
# in sentence
ui-recovery-label-has-never-been-saved-or = { $label } has never been saved or autosaved, so all of it has been lost.
# in sentence
ui-recovery-changes-since-the-last-save-or = Changes since the last save or autosave have been lost in { $names }.
# in said_when
ui-recovery-at-w = at { $w }
# in said_when, passed to else
ui-recovery-on-w = on { $w }
# in ago, passed to s
ui-recovery-just-now = just now
# in ago, passed to s
ui-recovery-s-min-ago = { $s } min ago
# in ago, passed to s
ui-recovery-s-h-ago = { $s } h ago
# in ago, passed to s
ui-recovery-value-days-ago = { $value } days ago
# in safe
ui-recovery-untitled = Untitled
# in session_dir
ui-recovery-autosave-has-no-folder = There is no folder for autosaves
# in autosave_failed, passed to map
ui-recovery-it-was-writing-to-d = {" "}It was saving to { $d }.
# in autosave_failed, passed to toast
ui-recovery-autosave-failed = Autosave failed
# in autosave_failed, passed to Some
ui-recovery-message-place-volastra-tries-again-in = { $message }{ $place } { -app } will try again in { $as_secs } minutes. Save to keep your changes.
# in autosave, passed to autosave_failed
ui-recovery-the-folder-for-autosaves-could-not = The folder for autosaves could not be created
# in kernel_lost, passed to toast_failure
ui-recovery-engine-name-stopped-and-could-not = { $engine_name } stopped and could not be restarted
# in restart_title, passed to last
ui-recovery-engine-stopped-and-was-started-again = { $engine } stopped and was restarted
# in restart_title, passed to map
ui-recovery-engine-was-started-again = { $engine } was restarted
# in last_words, passed to push
ui-recovery-kernel-process-is-gone-why = the engine stopped: { $why }
# in keeps_stopping
ui-recovery-it-stopped-restarts-times-in-as = The engine stopped { $restarts } times in { $as_secs } minutes, so it was not restarted.
# in keeps_stopping, passed to push
ui-recovery-restart-starts-it-and-opens-your = Restart starts the engine and opens your parts as they were last saved or autosaved.
# in keeps_stopping, passed to toast
ui-recovery-engine-keeps-stopping = { $engine } stopped repeatedly
# in keeps_stopping
ui-recovery-restart = Restart
# in restart_engine, passed to Err
ui-recovery-the-engine-is-starting = The engine is starting
# in restart_engine, passed to Err
ui-recovery-the-engine-is-running = The engine is running
# in restart_engine, passed to else
ui-recovery-engine-name-was-started-again = { $engine_name } was restarted
# in take_last_job, passed to Saving
ui-recovery-the-copy = The copy
# in take_last_job, passed to Task
ui-recovery-opening-path = Opening { $path }
# in engine_label, passed to kernel_status
ui-recovery-not-running = Not running
# in engine_name, passed to String
ui-recovery-the-engine = The engine
# in reopen_documents, passed to named
ui-recovery-opening-label-again = Opening { $label } again
# in reopen_documents, passed to push
ui-recovery-join-opened-again-from-the-last = { $join } was opened again from the last autosave
# in reopen_documents, passed to push
ui-recovery-join-opened-again-from-its-file = { $join } was opened again from its file. Changes since the last save have been lost.
# in reopen_documents, passed to push
ui-recovery-join-had-never-been-saved-or = { $join } had never been saved or autosaved, and is now empty
# in recover_command, passed to say_status
ui-recovery-the-autosaves-were-thrown-away = The autosaves were deleted
# in recover_command, passed to Err
ui-recovery-nothing-to-recover = There is nothing to recover
# in recover_command, passed to named
ui-recovery-recovering-label = Recovering { $label }
# in recover_failed, passed to toast
ui-recovery-label-could-not-be-recovered = { $label } could not be recovered
# in recover_failed, passed to Some
ui-recovery-message-its-autosave-is-kept-in = { $message } Its autosave is in { $dir }. You can recover it when you next open { -app }.
# in recovery_done, passed to say_status
ui-recovery-recovered-from-the-last-autosave-save = Recovered from the last autosave. Save to keep it.
# in recovery_interrupted, passed to Some
ui-recovery-the-autosaves-not-recovered-are-kept = The autosaves you did not recover are in { $join }. You can recover them when you next open { -app }.
# in recovery_debug, passed to Err
ui-recovery-dir-is-not-a-scratch-folder = { $dir } is not a scratch folder
# in recovery_debug, passed to Err
ui-recovery-debug-recovery-root-from-not-copied = debug.recovery_root: { $from } could not be copied: { $e }
# in recovery_debug, passed to Err
ui-recovery-debug-recovery-root-needs = debug.recovery_root needs {"{"}"dir"{"}"}
# in recovery_debug, passed to Err
ui-recovery-no-recovery-folder-debug-recovery-root = There is no recovery folder. Use debug.recovery_root first.
# in debug_engine, passed to ok_or_else
ui-recovery-debug-engine-no-failure-kind = debug.engine: there is no failure { $kind }
# in debug_engine, passed to Err
ui-recovery-debug-engine-takes-or = debug.engine accepts {"{"}"fail": kind{"}"} or {"{"}"start": "held"|"release"{"}"}
# in said_when: a day in a sentence ("decided yesterday"), lower case
ui-recovery-yesterday = yesterday
