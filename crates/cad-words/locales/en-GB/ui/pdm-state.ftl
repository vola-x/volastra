### Text of crates/cad-ui/src/pdm_state.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

ui-pdm-state-turn-imbrex-on-first-settings-imbrex = Turn on { -pdm } first in Settings › { -pdm }
ui-pdm-state-imbrex-could-not-start-on-this = { -pdm } could not start on this computer. Quit { -app } and open it again.
ui-pdm-state-local-files-will-continue-to-work = Local files still work, but you cannot sync with { -pdm } until the connection is restored.
ui-pdm-state-files-outside-imbrex-will-continue-to = Files outside { -pdm } still work, but { -pdm }'s files cannot be opened until the other { -app } quits.
ui-pdm-state-to-see-your-projects-your-locks = to see your projects, your locks and the reviews waiting for you
ui-pdm-state-what-is-on-this-computer-stays = Files on this computer are not changed.
# in away
ui-pdm-state-another-volastra-on-this-computer-has = Another { -app } on this computer is using { -pdm }'s files. Close it with Quit Other { -apps }…, and this one will connect.
# in away
ui-pdm-state-sync-is-disabled-until-the-server = Sync is off until the server and { -app } use the same { -pdm } API version
# in away
ui-pdm-state-sign-in-to-imbrex-first = Sign in to { -pdm } first
# in away
ui-pdm-state-another-imbrex-server-answers-at-the = A different { -pdm } server is running at the server's address. { -pdm } will connect when the one this computer is signed in to is back.
# in away
ui-pdm-state-the-imbrex-server-cannot-be-reached = The { -pdm } server could not be reached
# in not_loaded
ui-pdm-state-not-loaded-another-volastra-has-imbrexs = Not loaded, because another { -app } is using { -pdm }'s files
# in not_loaded, passed to link
ui-pdm-state-not-loaded-the-server-uses-a = Not loaded, because the server uses a different API version
# in not_loaded, passed to link
ui-pdm-state-not-loaded-not-signed-in = Not loaded, because you are not signed in
# in not_loaded
ui-pdm-state-not-loaded-another-imbrex-server-answers = Not loaded, because a different { -pdm } server is running at that address
# in not_loaded, passed to link
ui-pdm-state-not-loaded-the-server-cannot-be = Not loaded, because the server could not be reached
# in trouble
ui-pdm-state-imbrex-link-stopped = { -link } stopped
# in trouble, passed to Trouble
ui-pdm-state-volastra-is-starting-it-again-sync = { -app } is restarting it. Sync is paused until it has started.
# in trouble, passed to Trouble
ui-pdm-state-cant-reach-the-imbrex-server-at = The { -pdm } server at { $server } could not be reached
# in trouble, passed to Trouble
ui-pdm-state-no-answer-since-since-server-status = The server has not responded since { $since }. { -app } keeps checking.
# in trouble
ui-pdm-state-imbrex-offline = { -pdm } offline
# in trouble
ui-pdm-state-another-volastra-on-this-computer-is = Another { -app } on this computer is using { -pdm }
# in trouble, passed to Trouble
ui-pdm-state-imbrexs-files-on-this-computer-are = { $into } is using { -pdm }'s files on this computer. It may not have a window. Only one { -app } can use them at a time. Use Quit Other { -apps } to close it, and this one will connect.
# in trouble, passed to by
ui-pdm-state-the-volastra-at-exe-process-pid = the { -app } at { $exe } (process { $pid })
# in trouble, passed to by
ui-pdm-state-another-volastra-process-pid = another { -app } (process { $pid })
# in trouble
ui-pdm-state-another-volastra = another { -app }
# in trouble
ui-pdm-state-imbrex-in-use-elsewhere = { -pdm } in use elsewhere
# in trouble, passed to map_or
ui-pdm-state-the-organisation = the organisation
# in trouble, passed to Trouble
ui-pdm-state-another-imbrex-server-answers-at-server = A different { -pdm } server is running at { $server }
# in trouble: the server that answers, by its organisation. $org: the organisation's name
ui-pdm-state-org-s = { $org }'s
# in trouble, passed to Trouble
ui-pdm-state-it-is-into-not-ours-s = The server there is { $into }, but this computer is signed in to { $ours }. { -app } will connect when { $ours }'s server is back. To see which servers are running, go to Settings › { -pdm } › Servers on This Computer.
# in trouble, passed to org
ui-pdm-state-a-server-not-set-up-yet = a server that has not been set up yet
# in trouble, passed to Trouble
ui-pdm-state-another-server-answers = Another server answers
# in ways_in, passed to Checking
ui-pdm-state-looking-for-a-imbrex-server-at = Looking for an { -pdm } server at { $server }…
# in ways_in, passed to WaysIn
ui-pdm-state-sign-in-to-whose-for-stays = Sign in to { $whose } { $for }. { $stays }
# in ways_in, passed to sign_in_to
ui-pdm-state-o-s-server-at-server = { $o }'s server at { $server }
# in ways_in, passed to sign_in_to
ui-pdm-state-the-server-at-server = the server at { $server }
# in ways_in, passed to WaysIn
ui-pdm-state-sign-in-to-your-teams-imbrex = Sign in to your team's { -pdm } server { $for }. No server yet? { -pdm } can run on this computer, for you alone or until a team joins. { $stays }
# in say
ui-pdm-state-imbrex-link-stopped-and-is-starting = { -link } stopped and is restarting
# in say
ui-pdm-state-trim-end-matches-try-again = { $trim_end_matches }. Try again.
# in say
ui-pdm-state-the-imbrex-server-did-not-answer = The { -pdm } server took too long to respond. The change may still have been made, so check in { -pdm } before you try again.
# in say, passed to e
ui-pdm-state-the-store-is-not-reachable-at = The store at { $p } could not be reached. Only versions in this computer's cache can be opened.
# in say
ui-pdm-state-it-is-not-there = the file does not exist
# in say
ui-pdm-state-this-computer-is-not-allowed-to = this computer does not have permission
# in say
ui-pdm-state-the-disk-is-full = the disk is full
# in say
ui-pdm-state-something-of-that-name-is-there = there is already an item with that name
# in say
ui-pdm-state-it-took-too-long = it timed out
# in say
ui-pdm-state-the-system-refused-the-log-says = the system gave an error (the log has the details)
# in say
ui-pdm-state-the-imbrex-server-answered-something-this = { -app } could not read the { -pdm } server's response
# in device_name
ui-pdm-state-a-mac = A Mac
# in device_name
ui-pdm-state-a-windows-pc = A Windows PC
# in device_name, passed to else
ui-pdm-state-a-linux-computer = A Linux computer
# in move_cache, passed to Err
ui-pdm-state-to-has-files-already = { $to } already contains files
# in move_cache
ui-pdm-state-another-volastra-has-them-open = another { -app } is using them
# in pdm_setting, passed to ok_or
ui-pdm-state-the-caches-limit-is-a-number = The cache limit must be a number of GB
# in pdm_setting, passed to Err
ui-pdm-state-no-setting-called-other = there is no setting called { $other }
# in pdm_move_cache, passed to say_status
ui-pdm-state-imbrexs-files-on-this-computer-moved = { -pdm }'s files on this computer were moved to { $to }, because macOS can delete files in the Caches folder
# in pdm_start, passed to other
ui-pdm-state-refused-by-the-script = refused by the script
# in pdm_connect, passed to Some
ui-pdm-state-this-computers-sign-in-is-not = This computer's sign-in is no longer in the keychain. Sign in again.
# in pdm_connect, passed to Some
ui-pdm-state-the-keychain-did-not-give-volastra = { -app } could not read this computer's sign-in from the keychain ({ $trim_end_matches }). Unlock the keychain, or sign in again.
# in pdm_connected, passed to Offline
ui-pdm-state-the-server-has-not-answered-yet = The server has not responded yet
# in pdm_connect_failed, passed to pdm_token_refused
ui-pdm-state-signed-out-sign-in-again = You are signed out. Sign in again.
# in pdm_link_ended
ui-pdm-state-imbrex-link-stopped-and-is-starting-2 = { -link } stopped and is restarting.
# in pdm_signed_out
ui-pdm-state-the-server-no-longer-accepts-this = This computer's sign-in has expired or was removed. Sign in again to continue using { -pdm }.
# in pdm_check_server, passed to Failed
ui-pdm-state-type-the-servers-address-first = Type the server's address first
# in pdm_checked, passed to Failed
ui-pdm-state-no-imbrex-server-answers-at-server = There is no { -pdm } server at { $server }
# in pdm_sign_in, passed to refuse
ui-pdm-state-type-your-email-and-password-to = Type your email and password to sign in
# in pdm_sign_in, passed to fixed_clock
ui-pdm-state-volastra-scripted = { -app } (scripted)
# in pdm_signed_in, passed to e
ui-pdm-state-no-imbrex-server-answers-at-at = There is no { -pdm } server at { $at }
# in pdm_signed_in
ui-pdm-state-something-answers-at-at-but-it = The server at { $at } is not an { -pdm } server
# in pdm_signed_in
ui-pdm-state-that-email-and-password-do-not = That email and password do not match. If you were invited, join with your invitation link first. If you forgot your password, ask an admin.
# in pdm_sign_out
ui-pdm-state-this-computer-was-signed-out-of = This computer was signed out of { -pdm }. Sign in, then add it.
# in pdm_check_store, passed to Away
ui-pdm-state-not-reachable = Could not be reached
# in pdm_check_store, passed to Away
ui-pdm-state-share-not-mounted = Shared folder not connected
# in pdm_load_projects
ui-pdm-state-imbrexs-projects-could-not-be-read = { -pdm }'s projects could not be read: { $why }
# in pdm_load_projects
ui-pdm-state-away-your-work-is-saved-try = { $away }. Your work is saved. Try again when it is available.
# in pdm_why
ui-pdm-state-the-imbrex-server-uses-a-different = The { -pdm } server and { -app } use different API versions
# in pdm_notice, passed to pdm_token_refused
ui-pdm-state-this-computer-was-signed-out-sign = This computer was signed out. Sign in again.
# in pdm_command_run, passed to Err
ui-pdm-state-id-is-not-built-yet = { $id } is not supported yet
# in clear_store_cache: why the cache could not be cleared, after "The cache was not cleared"
ui-pdm-state-another-volastra-has-it-open = another { -app } is using it
# in pdm_clear_cache: Clear Cache… failed; $why is a reason
ui-pdm-state-the-cache-was-not-cleared-why = The cache could not be cleared: { LOWER_FIRST($why) }
# in pdm_cache_busy: why Clear Cache… waits, in its question and as it is refused
ui-pdm-state-wait-for-the-add-or-commit = Wait until everything has been sent to { -pdm }, then clear the cache
# in pdm_clear_cache, refused
ui-pdm-state-imbrex-is-not-running = { -pdm } is not running
# in cache_unsaved_said: why Clear Cache… waits; $first is a file's name, $more how many others
ui-pdm-state-save-or-close-first-first = { $more ->
    [0] Save or close { $first } first. It uses files in the cache, and its changes would be lost.
   *[other] Save or close { $first } and { $more } more first. They use files in the cache, and their changes would be lost.
}
# in away
ui-pdm-state-imbrex-is-being-updated = { -pdm } is being updated
# in not_loaded
ui-pdm-state-not-loaded-imbrex-is-being-updated = Not loaded, because { -pdm } is being updated
# in trouble
ui-pdm-state-sync-resumes-on-its-own-when = Sync resumes on its own when the update finishes
# in trouble: the status bar's
ui-pdm-state-updating-imbrex = Updating { -pdm }
