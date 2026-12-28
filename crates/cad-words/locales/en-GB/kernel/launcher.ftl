### Text of crates/cad-kernel/src/launcher.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in fmt, passed to else
kernel-launcher-its-last-output-trim-end = ; its last output:{"\u000A"}{ $trim_end }
# in fmt, passed to self
kernel-launcher-volastras-engine-was-not-found-looked = The engine of { -app } was not found. It should be at { $join }. Build it with make engine, or set { $env } to its path.
# in fmt
kernel-launcher-could-not-run-path-error = could not run { $path }: { $error }
# in fmt, passed to self
kernel-launcher-the-engine-exited-before-it-was = the engine exited before it was ready ({ $status }){ $output }
# in fmt, passed to self
kernel-launcher-the-engine-was-not-ready-after = the engine was not ready after { $secs } s and was stopped{ $output }
# in fmt, passed to self
kernel-launcher-protocol-version-mismatch-app-speaks-expected = the app and the engine are different versions (the app uses protocol { $expected }, the engine { $actual })
# in fmt, passed to self
kernel-launcher-the-engine-did-not-answer-kernel = the engine started but did not respond: { $error }{ $output }
# in fmt, passed to self
kernel-launcher-the-engines-start-was-stopped = the engine's start was stopped
# in spawn_until, passed to spawn_failed
kernel-launcher-its-pipes-were-not-opened = its pipes were not opened
# in spawn_until, passed to NoAnswer
kernel-launcher-bad-sentinel-line-line = bad sentinel line: { $line }
# in spawn_until, passed to Exited
kernel-launcher-closed-its-output = closed the connection
