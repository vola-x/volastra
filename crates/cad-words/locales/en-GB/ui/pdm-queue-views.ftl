### Text of crates/cad-ui/src/pdm_queue_views.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in state_look
ui-pdm-queue-views-pending = Pending
# in state_look
ui-pdm-queue-views-making = Making
# in state_look
ui-pdm-queue-views-uploading = Uploading
# in state_look
ui-pdm-queue-views-done = Done
# in state_look
ui-pdm-queue-views-failed = Failed
# in item_title, passed to unwrap_or_else
ui-pdm-queue-views-an-item = An item
# in release_line, passed to unwrap_or_else
ui-pdm-queue-views-a-release = A release
# in release_line
ui-pdm-queue-views-title-level-released-when = { $title } · { $level } · released { LOWER($when) }
# in status_pill, passed to child
ui-pdm-queue-views-outputs-done-of-all = Outputs { $done } of { $all }
# in popover, passed to child
ui-pdm-queue-views-release-queue = Release queue
# in popover, passed to child
ui-pdm-queue-views-done-of-all-outputs = { $done } of { $all } outputs
# in popover, passed to child
ui-pdm-queue-views-all-outputs-are-made = All files have been created.
# in popover, passed to btn
ui-pdm-queue-views-retry = Retry
# in popover, passed to child
ui-pdm-queue-views-more-more-pending = { $more } more pending
# in popover
ui-pdm-queue-views-go-on-with-volastra-closed = Continue after { -app } is closed
# in popover, passed to btn
ui-pdm-queue-views-show-queue = Show Queue
# in popover, passed to child
ui-pdm-queue-views-the-release-is-final-only-its = The release is final. Only its files are still being created.
# in page, passed to child
ui-pdm-queue-views-step-pdf-dxf-and-pictures-of = STEP, PDF, DXF and image files for releases made on this computer.
# in page
ui-pdm-queue-views-when-you-quit-a-helper-keeps = When you quit, a helper keeps creating and uploading files until they are finished. If this computer is no longer used, { -app } on any other computer can create the missing files.
# in page, passed to child
ui-pdm-queue-views-loading = Loading…
# in page, passed to child
ui-pdm-queue-views-nothing-in-the-queue = The queue is empty.
# in page, passed to map
ui-pdm-queue-views-made-on-name-s-computer = {" "}· made on { $name }'s computer
# in page, passed to child
ui-pdm-queue-views-count-of-count-done = { $count } of { $count } done
# in release_card
ui-pdm-queue-views-at-w = at { $w }
# in release_card, passed to else
ui-pdm-queue-views-on-w = on { $w }
# in release_card, passed to else
ui-pdm-queue-views-approved-by-join = {" "}· approved by { $join }
# in release_card
ui-pdm-queue-views-released-by-who-when-approved = released by { $who } { $when }{ $approved }
# in release_card, passed to mono
ui-pdm-queue-views-done-of-count = { $done } of { $count }
# in release_card, passed to btn
ui-pdm-queue-views-retry-failed = Retry Failed
# in release_card, passed to btn
ui-pdm-queue-views-save = Save
# in quit_dialog, passed to unwrap_or_else
ui-pdm-queue-views-the-release = the release
# in quit_dialog, passed to child
ui-pdm-queue-views-n-output-else-of-rel-are = { $n ->
    [one] { $n } file for { $rel } is not finished yet
   *[other] { $n } files for { $rel } are not finished yet
}
# in quit_dialog, passed to background
ui-pdm-queue-views-the-release-is-final-when-you = The release is final. When you quit, a helper keeps creating and uploading its files until they are finished.
# in quit_dialog
ui-pdm-queue-views-the-release-is-final-when-you-2 = The release is final. When you quit, the files wait until { -app } opens again.
# in quit_dialog, passed to child
ui-pdm-queue-views-title-s-kind-failed-retry-it = The { $kind } of { $title } failed. Retry it here or on any computer.
# in quit_dialog, passed to background
ui-pdm-queue-views-quit-and-go-on-in-background = Quit and Continue in Background
# in quit_dialog, passed to else
ui-pdm-queue-views-quit = Quit
# in quit_dialog
ui-pdm-queue-views-quit-volastra = Quit { -app }
# in files_card, passed to btn
ui-pdm-queue-views-save-all = Save All
# in files_card
ui-pdm-queue-views-files = Files
# in release_card: a day in a sentence ("decided yesterday"), lower case
ui-pdm-queue-views-yesterday = yesterday
# in release_card, passed to header
ui-pdm-queue-views-item = Item
# in release_card, passed to header
ui-pdm-queue-views-output = Output
# in release_card, passed to header
ui-pdm-queue-views-state = State
# in popover: how many of the queue's outputs stand each way, side by side ("3 done · 1 failed"). $n: how many; $state: done, making, uploading, pending or failed, the message's choice
ui-pdm-queue-views-n-outputs-state = { $n } { $state ->
    [done] done
    [making] making
    [uploading] uploading
    [pending] pending
   *[failed] failed
}
