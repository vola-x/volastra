### Text of crates/pdm-client/src/link.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in runnable, passed to Err
pdm-client-link-v-version-is-not-kept-on = v{ $version } is not on this computer
# in runnable, passed to map_err
pdm-client-link-its-signature-e = its signature: { $e }
# in runnable, passed to Err
pdm-client-link-v-version-is-older-than-the = v{ $version } is older than the { -link } this { -app } was released with (v{ $released_with })
# in runnable, passed to Err
pdm-client-link-v-version-is-not-signed-by = v{ $version } is not signed by the release key{ $else }
# in runnable
pdm-client-link-none-in-this-build = {" "}(none in this build)
# in fetch_waits, passed to Some
pdm-client-link-imbrex-link-v-version-is-downloaded = { -link } v{ $version } is not available to download yet
# in fetch_waits, passed to Some
pdm-client-link-this-build-of-volastra-cannot-check = This build of { -app } cannot check { -link }'s builds
