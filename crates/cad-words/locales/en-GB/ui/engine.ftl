### Text of crates/cad-ui/src/engine.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

ui-engine-volastras-engine-could-not-start = { -app }'s engine could not start
ui-engine-starting-the-engine = Starting the engine
# the status bar, the hint and Settings while the engine starts (… as it goes on)
ui-engine-starting-the-engine-now = Starting the engine…
ui-engine-the-engine-is-not-running = The engine is not running
ui-engine-the-engine-stopped-while-working-on = The engine stopped unexpectedly while it was working on this
# in run_numbered, passed to Spawn
ui-engine-mock-kernel = test engine
# in run_numbered, passed to map_err
ui-engine-it-stopped = the engine stopped
# in run_numbered, passed to Started
ui-engine-mock-kernel-2 = Test engine
# in run_numbered, passed to Started
ui-engine-the-in-process-stand-in-for = The test engine built into the app (--mock-kernel)
# in start_reason
ui-engine-it-is-not-where-volastra-looks = The engine is missing from { -app }'s folder. Install { -app } again to fix this.
# in start_reason, passed to failure
ui-engine-its-program-could-not-be-run = The engine could not be started.
# in start_reason, passed to failure
ui-engine-it-stopped-while-it-was-starting = The engine stopped while it was starting.
# in start_reason
ui-engine-it-was-not-ready-after-secs = The engine was not ready after { $secs }, so it was stopped.
# in start_reason
ui-engine-it-belongs-to-another-version-of = The engine belongs to another version of { -app }. Install { -app } again to fix this.
# in start_reason, passed to failure
ui-engine-it-started-but-did-not-answer = The engine started but did not respond.
# in start_reason, passed to failure
ui-engine-its-start-was-stopped = The engine was stopped while starting.
# in duration, passed to secs
ui-engine-s-seconds = { $s ->
    [one] { $s } second
   *[other] { $s } seconds
}
# in duration, passed to secs
ui-engine-s-minutes = { $s ->
    [one] { $s } minute
   *[other] { $s } minutes
}
# in say
ui-engine-the-engines-answer-could-not-be = The engine's response could not be read
# in say
ui-engine-the-engines-answer-was-not-one = { -app } did not recognise the engine's response
# in sample_failure, passed to Exited
ui-engine-exit-status-1 = exit status: 1
# in sample_failure
ui-engine-thread-main-panicked-at-crates-cad = thread 'main' panicked at crates/cad-engine/src/main.rs:41:5:{"\u000A"}dyld: Library not loaded: @rpath/libTKernel.8.0.dylib
