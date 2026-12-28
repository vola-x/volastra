### Text of crates/cad-extension/src/manifest.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# an error's message
extension-manifest-id-value-must-be-lowercase-letters = id `{ $value }` must be lowercase letters, digits or _
# an error's message
extension-manifest-program-is-empty = program is empty
# an error's message
extension-manifest-value-was-not-found = `{ $value }` was not found
# an error's message
extension-manifest-mode-id-value-must-be-lowercase = mode id `{ $value }` must be lowercase
# an error's message
extension-manifest-mode-mode-reads-reads-only-part = mode `{ $mode }` uses `{ $reads }`, but only `part` is supported
# an error's message
extension-manifest-command-command-must-start-with-id = command `{ $command }` must start with `{ $id }.`
# an error's message
extension-manifest-command-command-must-be-id-verb = command `{ $command }` must be `{ $id }.<verb>`
# an error's message
extension-manifest-command-value-needs-exactly-one-of = command `{ $value }` needs exactly one of `opens`, `action` and `verb`
# an error's message
extension-manifest-command-command-opens-unknown-mode-mode = command `{ $command }` opens unknown mode `{ $mode }`
# in missing_words, passed to needs
extension-manifest-name-needs-name2 = { $name } needs { $name2 }
# in missing_words, passed to needs
extension-manifest-name-needs-name2-get = { $name } needs { $name2 }. { $get }
# in missing_words, passed to needs
extension-manifest-name-needs-program-which-is-not = { $name } needs { $program }, which is not on this computer. Install it, then click Start Again.
# An extension's manifest names another extension protocol. $speaks: the manifest's; $ours: the app's
extension-manifest-protocol = it was made for a different version of { -app } (extension protocol { $speaks }, not { $ours })
