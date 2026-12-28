### Text of crates/cad-ui/src/pdm_link.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in stopped_why, passed to String
ui-pdm-link-imbrex-link-stopped = { -link } stopped
# in start, passed to Other
ui-pdm-link-exe-did-not-start-e = { $exe } could not be started: { $e }
# in start, passed to Other
ui-pdm-link-imbrex-links-pipes-did-not-open = { -app } could not connect to { -link }
# in start, passed to Protocol
ui-pdm-link-imbrex-links-answer-does-not-read = The response from { -link } could not be read: { $e }
# in start, passed to within
ui-pdm-link-imbrex-links-hello = { -link }'s hello
# in start, passed to Other
ui-pdm-link-imbrex-link-did-not-answer-e = { -link } did not respond: { $e }
# in start, passed to Other
ui-pdm-link-imbrex-link-link-uses-local-protocol = { -link } { $link } and { -app } do not work together, because they use different versions (local protocol v{ $local } and v{ $local2 }).
# in once_of, passed to Offline
ui-pdm-link-imbrex-link-did-not-answer-within = { -link } did not respond within 2 minutes
# in once_of, passed to Offline
ui-pdm-link-imbrex-link-stopped-before-it-answered = { -link } stopped before it responded
# in connect, passed to within
ui-pdm-link-signing-in = signing in
