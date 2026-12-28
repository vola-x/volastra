### Text of crates/pdm-client/src/lib.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# an error's message
pdm-client-lib-the-server-cannot-be-reached-value = The server cannot be reached: { $value }
# an error's message
pdm-client-lib-the-server-did-not-answer-value = The server did not respond to { $value } in time
# an error's message
pdm-client-lib-not-a-servers-address-value = { $value } is not a server address
# an error's message
pdm-client-lib-the-servers-answer-did-not-read = The server's response could not be read: { $value }
# an error's message
pdm-client-lib-the-store-at-value-cannot-be = The store at { $value } cannot be reached
# an error's message
pdm-client-lib-value-is-another-organisations-store = { $value } belongs to another organisation
# an error's message
pdm-client-lib-value-has-files-in-it-already = { $value } is not empty. Choose an empty folder for the store.
# an error's message
pdm-client-lib-path-is-not-the-file-of = { $path } does not match the version it is stored as
# an error's message
pdm-client-lib-value-was-written-already-with-other = { $value } already exists with different contents
# an error's message
pdm-client-lib-that-branch-is-not-locked-on = That branch is not locked on this computer
# an error's message
pdm-client-lib-that-branch-has-work-not-committed = That branch has uncommitted changes. Commit or discard them.
# an error's message
pdm-client-lib-nothing-has-changed-since-the-last = Nothing has changed since the last commit
# an error's message
pdm-client-lib-that-branch-moved-on-from-another = This branch was updated from another of your computers after you started editing here
# an error's message
pdm-client-lib-that-item-has-no-production-release = That item does not have a Production release to use
# an error's message: what is still busy, and the action to try again ("committing it")
pdm-client-lib-imbrex-on-this-computer-is-still-busy = { -pdm } on this computer is still busy with an earlier change. Try { $value } again in a moment.
# an error's message: the user stopped a download, or closed the tab it was for
pdm-client-lib-the-download-was-stopped = The download was stopped
# A folder chosen as a store that is not one. $path: the folder
pdm-client-lib-not-a-store = { $path } is not an { -pdm } store
# Another copy of the app on this computer uses the cache. $path: the cache's folder
pdm-client-lib-cache-in-use = Another { -app } is using the cache at { $path }
