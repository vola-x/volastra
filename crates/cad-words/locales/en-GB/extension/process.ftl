### Text of crates/cad-extension/src/process.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# an error's message
extension-process-could-not-start-program-source = could not start { $program }: { $source }
# an error's message
extension-process-it-stopped-before-it-was-ready = it stopped before it was ready{ $tail }
# an error's message
extension-process-it-did-not-answer-hello-value = it did not respond when it was started: { $value }
# An extension did not say it was ready in time. $wait: how long it was given, as "10s"
extension-process-timeout = it did not say it was ready within { $wait }
# An extension started speaking another extension protocol. $actual: the extension's; $expected: the app's
extension-process-protocol = it was made for a different version of { -app } (extension protocol { $actual }, not { $expected })
