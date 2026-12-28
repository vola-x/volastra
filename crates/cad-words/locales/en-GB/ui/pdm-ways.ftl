### Text of crates/cad-ui/src/pdm_ways.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

ui-pdm-ways-this-local-imbrex-server-was-set = This local { -pdm } server was set up by an older { -app }, without a container engine. { -app } cannot start, stop or delete it.
# in pdm_copy_mismatch
ui-pdm-ways-the-imbrex-server-is-not-out = The { -pdm } server is up to date
# in pdm_copy_mismatch
ui-pdm-ways-the-imbrex-server-at-address-must = The { -pdm } server at { $address } must be updated. Sync is off until then.{ $versions }
# in pdm_local_folder
ui-pdm-ways-no-local-imbrex-server-is-set = No local { -pdm } server is set up on this computer
# in pdm_local_folder
ui-pdm-ways-this-computer-is-not-using-the = This computer is not using the local { -pdm } server.
# in pdm_stop_local, passed to Err
ui-pdm-ways-stop-server-has-no-other = pdm.stop_local does not have a step called { $other }
# in pdm_delete_local, passed to Err
ui-pdm-ways-delete-server-has-no-other = pdm.delete_local does not have a step called { $other }
# in pdm_delete_local_go, passed to Err
ui-pdm-ways-type-org-to-confirm = Type { $org } to confirm.
# in pdm_deleted, passed to say_status
ui-pdm-ways-the-local-imbrex-server-is-deleted = The local { -pdm } server was deleted. Copies of its database from before each update are in { $kept }.
# in pdm_deleted
ui-pdm-ways-the-local-imbrex-server-is-deleted-2 = The local { -pdm } server was deleted.
# in pdm_disconnect
ui-pdm-ways-not-connected-to-imbrex = Not connected to { -pdm }
# in pdm_disconnect, passed to Err
ui-pdm-ways-disconnect-has-no-other = pdm.disconnect does not have a step called { $other }
# in pdm_disconnect_go, passed to push
ui-pdm-ways-your-locked-files-stay-locked-sign = Your locked files are still locked. Sign in again to unlock them.
# in pdm_disconnect_go, passed to push
ui-pdm-ways-the-downloaded-files-were-not-deleted = The downloaded files were not deleted. They are in { $cache }.
# in pdm_disconnect_go, passed to push
ui-pdm-ways-refused-files-could-not-be-unlocked = { $refused ->
    [one] { $refused } file could not be unlocked. Sign in again to unlock it.
   *[other] { $refused } files could not be unlocked. Sign in again to unlock them.
}
# in pdm_disconnect_go, passed to push
ui-pdm-ways-your-locked-files-stay-locked-trim = Your locked files are still locked ({ $trim_end_matches }). Sign in again to unlock them.
# in pdm_disconnect_go, passed to push
ui-pdm-ways-the-downloaded-files-were-not-deleted-2 = The downloaded files were not deleted: { $trim_end_matches }.
# in pdm_disconnect_finish, passed to push
ui-pdm-ways-the-local-imbrex-server-was-not = The local { -pdm } server was not stopped: { $trim_end_matches }
# in pdm_disconnect_finish
ui-pdm-ways-disconnected-from-imbrex-your-account-was = Disconnected from { -pdm }. Your account was not deleted.
# in pdm_disconnect_finish
ui-pdm-ways-disconnected-from-imbrex = Disconnected from { -pdm }.
