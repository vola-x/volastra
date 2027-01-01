### Text of crates/cad-ui/src/pdm_version.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in both
ui-pdm-version-imbrex-is-server-api-n-volastra = { -pdm } is { $server } (API { $n }). { -app } uses { -link } { $link } (API { $protocol }).
# in both, passed to server_api
ui-pdm-version-imbrex-is-server-volastra-uses-imbrex = { -pdm } is { $server }. { -app } uses { -link } { $link }.
# in pdm_mismatch_words
ui-pdm-version-this-imbrex-server-is-older-than = This { -pdm } server is older than this { -app }
# in pdm_mismatch_words
ui-pdm-version-this-volastra-is-older-than-its = This { -app } is older than its { -pdm } server
# in pdm_mismatch_words
ui-pdm-version-the-imbrex-server-uses-a-different = The { -pdm } server uses a different API version
# in pdm_mismatch_words
ui-pdm-version-the-server-at-address-uses-imbrex = The server at { $address } uses { -pdm } API v{ $n }. This { -app } uses v{ $protocol }.
# in pdm_mismatch_words, passed to server
ui-pdm-version-the-server-at-address-uses-a = The server at { $address } uses a different { -pdm } API version than this { -app } (v{ $protocol }).
# in pdm_mismatch_words
ui-pdm-version-ask-an-admin-to-update-it = Ask an admin to update it.
# in pdm_mismatch_words
ui-pdm-version-it-runs-on-this-computer-update = The server is on this computer. Update it with Update Server.
# in pdm_mismatch_words
ui-pdm-version-update-this-volastra-or-use-the = Update this { -app }, or use the one that matches the server.
# in pdm_mismatch_words
ui-pdm-version-update-the-server-to-this-volastras = Update the server to this { -app }'s version, or use the { -app } that matches it.
# in pdm_mismatch_words, passed to Mismatch
ui-pdm-version-speaks-sync-is-disabled-until-they = { $speaks } Sync is off until they match, and nothing on this computer is changed. { $todo }
# in harness_release_newest (a debug command): no item named
ui-pdm-version-which-item = No item was given
# in harness_release_newest (a debug command): the item's versions are still being read
ui-pdm-version-that-items-versions-are-not-read = That item's versions are still loading
# in pdm_mismatch_words
ui-pdm-version-update-it-with-update-server = Update it with Update Server.
# in pdm_mismatch_words, while an update runs
ui-pdm-version-imbrex-is-being-updated = { -pdm } is being updated
# in pdm_mismatch_words, under it
ui-pdm-version-sync-resumes-on-its-own-when = Sync resumes on its own when the update finishes
