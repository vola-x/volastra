### Text of crates/cad-ui/src/pdm_transfer_views.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in title_of, passed to unwrap_or_else
ui-pdm-transfer-views-files = Files
# in status_item, passed to else
ui-pdm-transfer-views-failed-transfers-stopped = { $failed ->
    [one] { $failed } transfer stopped
   *[other] { $failed } transfers stopped
}
# in status_item, passed to up
ui-pdm-transfer-views-name-sent = { $name } sent
# in status_item, passed to else
ui-pdm-transfer-views-name-is-here = { $name } has been downloaded
# in status_item, passed to else
ui-pdm-transfer-views-all-here = All downloaded
# in status_item, passed to small
ui-pdm-transfer-views-running-transfers = { $running } transfers
# in status_item, passed to small
ui-pdm-transfer-views-l-left = { $l } left
# in popover, passed to child
ui-pdm-transfer-views-transfers = Transfers
# in popover, passed to child
ui-pdm-transfer-views-no-transfers = No transfers.
# in popover, passed to child
ui-pdm-transfer-views-stopped-why = Stopped: { $why }
# in popover, passed to btn
ui-pdm-transfer-views-dismiss = Dismiss
# in popover, passed to btn
ui-pdm-transfer-views-try-again = Try Again
# in popover, passed to else
ui-pdm-transfer-views-all-all-files = { $all ->
    [1] The file
   *[other] All { $all } files
}
# in popover, passed to Up
ui-pdm-transfer-views-files-sent-and-checked = { $files } sent and checked
# in popover, passed to else
ui-pdm-transfer-views-files-here-and-checked = { $files } downloaded and checked
# in popover, passed to else. $here2: sent or here, the message's choice
ui-pdm-transfer-views-done-of-total-here-of-all = { $done } of { $total } · { $here } of { $all } files { $here2 ->
    [sent] sent
   *[here] downloaded
}
# in popover: as above for the only transfer, whose files its last line
# counts: "9.1 MB of 25.6 MB"
ui-pdm-transfer-views-done-of-total = { $done } of { $total }
# in popover: its last line, the files of every transfer together
ui-pdm-transfer-views-here-of-all-transferred = { $all ->
    [one] { $here } of { $all } file transferred
   *[other] { $here } of { $all } files transferred
}
# in fetch_mark
ui-pdm-transfer-views-asking = Asking…
# in fetch_mark
ui-pdm-transfer-views-opening-2 = Opening…
# in popover, passed to push_str
ui-pdm-transfer-views-l-left-2 = {" "}· { $l } left
# in status_item: an Add's or a Commit's items not moving yet
ui-pdm-transfer-views-n-to-go = { $n } to go
# in queued: an item of the Add whose turn has not come
ui-pdm-transfer-views-waiting = Waiting
# in queued: an item the Commit's tree could not commit
ui-pdm-transfer-views-not-committed = Not committed
# in queued: an item the Add's tree could not add
ui-pdm-transfer-views-not-added-to-imbrex = Not added to { -pdm }
# in queued: an item that uses a part that could not be added
ui-pdm-transfer-views-waits-for-a-part-not-added = Waiting for a part that could not be added
# in queued: the heading over them
ui-pdm-transfer-views-n-more-to-go = { $n } more to go
# in queued: opens the Add's or Commit's tree
ui-pdm-transfer-views-show-all = Show All
