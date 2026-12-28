### Text of crates/cad-ui/src/pdm_docs.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in label, passed to self
ui-pdm-docs-nothing-to-commit = Nothing to Commit
# in label, passed to self
ui-pdm-docs-committing = Committing…
# in label
ui-pdm-docs-commit-changes = Commit Changes
# in label
ui-pdm-docs-commit-n-changes = { $n ->
    [one] Commit { $n } Change
   *[other] Commit { $n } Changes
}
# in doing, passed to self
ui-pdm-docs-saving-it = saving it
# in doing, passed to self
ui-pdm-docs-weighing-it-for-its-manifest = calculating its mass
# in doing
ui-pdm-docs-sending-it-to-the-imbrex-server = sending it to the { -pdm } server
ui-pdm-docs-bringing-it-up-to-date-with = Getting the changes you committed on your other computer. Try again in a moment.
# in pdm_hint, passed to page
ui-pdm-docs-p-s-settings-a-change-here = { $p }'s settings. A change here only applies to this project.
# in pdm_hint, passed to page
ui-pdm-docs-organisation-settings-a-change-applies-to = Organisation settings. A change applies to every project that does not have its own setting.
# in pdm_hint
ui-pdm-docs-name-is-not-locked-click-the = { $name } is not locked · Continue its branch or start a new one to edit it
# in pdm_hint
ui-pdm-docs-name-is-a-committed-version-click = { $name } is a committed version · Start a new branch to edit it
# in pdm_hint
ui-pdm-docs-name-label-is-released-and-never = { $name } { $label } is released and cannot be changed · Start a new branch to edit it
# in pdm_hint
ui-pdm-docs-you-have-name-locked-on-name2 = You have { $name } locked on { $name2 } · Continue here to edit it
# in pdm_hint
ui-pdm-docs-name-has-name2-locked-start-a = { $name } has { $name2 } locked · Start a new branch to edit it
# in pdm_where, passed to map_or
ui-pdm-docs-on-b = {" "}on { $b }
# in pdm_where, passed to DocWhere
ui-pdm-docs-released-as-label-on = Released as { $label }{ $on }
# in pdm_where
ui-pdm-docs-from-v-on-changes-not-committed = From { $v }{ $on }, with changes that are not committed
# in pdm_where
ui-pdm-docs-nothing-committed-on-yet = Nothing committed{ $on } yet
# why a released part, assembly or drawing cannot be changed: the status bar
# after a try, and the tooltip of every control greyed in it. "New Branch From
# <release>" is the button over the view. $label: the release, as "A".
ui-pdm-docs-label-is-released-start-a-branch = Release { $label } cannot be changed. Start a new branch to edit.
# the same, for a committed version, or a branch nobody has locked. $n: its number
ui-pdm-docs-v-n-is-committed-start-a-branch = v{ $n } is committed and cannot be changed. Start a new branch to edit.
# the same, where its number is not known yet
ui-pdm-docs-it-is-committed-start-a-branch = This version cannot be changed. Start a new branch to edit.
# the same, for a branch someone else has locked. $name: who
ui-pdm-docs-name-has-it-locked-start-a-branch = { $name } has this branch locked. Start a new branch to edit.
# the same, for one the user has locked on another computer. $name: the
# computer. "Continue Here" is the button over the view
ui-pdm-docs-you-have-it-locked-continue-here = You have this branch locked on { $name }. Continue here to edit.
# in pdm_open, passed to ok_or
ui-pdm-docs-which-item = No item was given
# in pdm_open, passed to Err
ui-pdm-docs-that-version-is-not-known-yet = That version is not loaded yet. Open the item's page first.
# in pdm_open, passed to unwrap_or_else
ui-pdm-docs-the-item = the item
# in pdm_open, passed to say_status
ui-pdm-docs-opening-title = Opening { $title }…
# in pdm_open, passed to Protocol
ui-pdm-docs-nothing-to-open = there is nothing to open
# in pdm_open, passed to pdm_action_failed
ui-pdm-docs-not-opened = Not opened
# in pdm_lock, passed to ok_or
ui-pdm-docs-no-item = There is no item
# in pdm_lock
ui-pdm-docs-not-in-imbrex-yet-add-to = This is not in { -pdm } yet. Use Add to { -pdm } first.
# in pdm_doc_arg, passed to ok_or_else
ui-pdm-docs-open-a-part-an-assembly-or = Open a part, an assembly or a drawing first
# in pdm_take_lock, passed to say_status
ui-pdm-docs-locking = Locking…
# in pdm_take_lock, passed to pdm_say_failed
ui-pdm-docs-away-locks-wait = { $away }. Locking is not available until it is back.
# in pdm_lock_failed, passed to pdm_action_failed
ui-pdm-docs-not-locked = Not locked
# in pdm_now_editing, passed to say_status
ui-pdm-docs-locked-your-changes-save-into-your = Locked. Your changes are saved to your branch.
# in pdm_point_file, passed to Failed
ui-pdm-docs-pointing-it-at-its-working-copy = Switch to the working copy
# in pdm_reload, passed to named
ui-pdm-docs-opening-label = Opening { $label }
# in pdm_start_editing, passed to EditChoice
ui-pdm-docs-open-name = Open { $name }
# in pdm_start_editing, passed to EditChoice
ui-pdm-docs-you-have-it-locked-here-at = You have it locked on this computer, at v{ $h }.
# in pdm_start_editing, passed to EditChoice
ui-pdm-docs-carry-on-name-here = Continue { $name } Here
# in pdm_start_editing, passed to EditChoice
ui-pdm-docs-you-have-it-locked-on-name = You have it locked on { $name }, at v{ $h }. Any uncommitted changes there are not affected.
# in pdm_start_editing, passed to EditChoice
ui-pdm-docs-carry-on-name = Continue { $name }
# in pdm_start_editing, passed to EditChoice
ui-pdm-docs-your-changes-become-v-next-after = Your changes will become v{ $next }, after { $label }.
# in pdm_start_editing, passed to EditChoice
ui-pdm-docs-from-its-latest-v-h-your = Starts from the latest version (v{ $h }). Your changes become v{ $next }.
# in pdm_start_editing, passed to EditChoice
ui-pdm-docs-new-branch-from-label = New Branch From { $label }…
# in pdm_start_editing, passed to own
ui-pdm-docs-locked-to-you-name-stays-as = Locked to you. { $name } is not changed.
# in pdm_start_editing, passed to own
ui-pdm-docs-locked-to-you = Locked to you.
# in pdm_start_editing, passed to Some
ui-pdm-docs-name-has-name2-locked = { $name } has { $name2 } locked.
# in pdm_start_editing, passed to StartEditing
ui-pdm-docs-start-editing-title = Start editing { $title }
# in pdm_branch, passed to ok_or
ui-pdm-docs-branch-from-which-version = No version was given to branch from
# in pdm_branch, passed to Err
ui-pdm-docs-name-the-new-branch-first = Type a name for the new branch first
# in pdm_branch, passed to Err
ui-pdm-docs-main-is-the-items-production-releases = Main is reserved for the item's production releases. Use another name for the branch.
# in pdm_branch, passed to say_status
ui-pdm-docs-starting-name = Starting { $name }…
# in pdm_branch, passed to say_status
ui-pdm-docs-started-name-the-branch-it-came = { $name } started. The branch it came from is unlocked.
# in pdm_branch, passed to say_status
ui-pdm-docs-started-name-the-branch-it-came-2 = { $name } started. The branch it came from is still locked, because it has uncommitted changes.
# in pdm_branch, passed to pdm_say_failed
ui-pdm-docs-started-name-the-branch-it-came-3 = { $name } started. The branch it came from is still locked: { $say }
# in pdm_branch, passed to pdm_action_failed
ui-pdm-docs-no-branch-started = The branch could not be created
# in pdm_branch, passed to pdm_say_failed
ui-pdm-docs-away-branches-wait = { $away }. Branches are not available until it is back.
# in pdm_unlock, passed to Err
ui-pdm-docs-it-is-not-locked-here = This item is not locked on this computer
# in pdm_unlock, passed to pdm_action_failed
ui-pdm-docs-not-unlocked = Could not be unlocked
# in pdm_head_moved, passed to unwrap_or_else
ui-pdm-docs-it = This item
# in pdm_head_moved, passed to toast
ui-pdm-docs-label-is-not-locked-here-any = { $label } is no longer locked on this computer
# in pdm_head_moved, passed to Some
ui-pdm-docs-the-branch-was-unlocked-from-another = The branch was unlocked from another of your computers. Your unsaved changes are still in this tab. Use Save As to save them to a file.
# in pdm_head_moved, passed to toast
ui-pdm-docs-title-moved-on = { $title } moved on
# in pdm_head_moved, passed to Some
ui-pdm-docs-label-has-unsaved-changes-so-it = { $label } has unsaved changes, so it shows the earlier version until you reopen it.
# in pdm_unlock_closed, passed to ok_or
ui-pdm-docs-open-it-to-unlock-it = Open this to unlock it
# in pdm_unlock_closed, passed to say_status
ui-pdm-docs-unlocked-anyone-may-lock-the-branch = Unlocked. Anyone can lock the branch and continue.
# in pdm_unlock_closed, passed to pdm_say_failed
ui-pdm-docs-it-has-work-not-committed-open = This has uncommitted changes. Open it to commit or discard them.
# in pdm_ask, passed to ok_or
ui-pdm-docs-which-branch = No branch was given
# in pdm_ask, passed to unwrap_or
ui-pdm-docs-its-holder = the person who locked it
# in pdm_ask
ui-pdm-docs-asked-who-to-unlock-you-are = { $who } has been asked to unlock it. You will be told when it is unlocked.
# in pdm_ask
ui-pdm-docs-asked-who-to-commit = Asked { $who } to commit
# in pdm_ask
ui-pdm-docs-volastra-tells-you-when-it-is = { -app } will tell you when it is unlocked
# in pdm_ask, passed to pdm_action_failed
ui-pdm-docs-not-asked = The request could not be sent
# in pdm_open_commit, passed to Err
ui-pdm-docs-nothing-to-commit-no-changes-on = Nothing to commit. There are no changes on the branches you have locked.
# in pdm_open_commit
ui-pdm-docs-it-is-being-added-to-imbrex = This is being added to { -pdm }. Wait until it finishes.
# in pdm_open_commit
ui-pdm-docs-it-is-being-committed-wait-for = This is being committed. Wait until it finishes.
# in pdm_open_commit, passed to Err
ui-pdm-docs-away-your-work-is-saved-add = { $away }. Your work is saved. Add it when { -pdm } is available again.
# in pdm_open_commit
ui-pdm-docs-reading-imbrexs-projects-the-add-opens = Loading the projects from { -pdm }. The Add window opens when they are ready.
# in pdm_open_commit, passed to Err
ui-pdm-docs-you-are-in-no-project-yet = You are not in a project yet. Ask an admin to add you to one.
# in pdm_open_commit, passed to Err
ui-pdm-docs-nothing-to-commit-no-changes-since = Nothing to commit. There are no changes since the last version.
# in pdm_commit, passed to Err
ui-pdm-docs-pick-something-to-commit = Select something to commit
# in pdm_commit, passed to Err
ui-pdm-docs-say-what-changed-the-message-is = Type what changed. This is the message for the new version.
# in pdm_commit, passed to Err
ui-pdm-docs-title-is-used-at-two-versions = { $title } is used here at two versions. Set all its instances to the same version, then commit.
# in pdm_commit
ui-pdm-docs-added-to-imbrex = Added to { -pdm }
# in pdm_commit
ui-pdm-docs-a-part-not-in-imbrex-is = Choose a project for each part that is not in { -pdm } yet
# in pdm_commit, passed to Err
ui-pdm-docs-only-what-you-have-locked-here = Only items you have locked on this computer can be committed
# in pdm_commit
ui-pdm-docs-give-it-a-title-it-is = Type a title. It is the name shown in { -pdm }.
# in pdm_save_blocker
ui-pdm-docs-add-it-to-imbrex = add it to { -pdm }
# in pdm_save_blocker, passed to else
ui-pdm-docs-commit-it = commit it
# in pdm_save_blocker
ui-pdm-docs-a-sketch-on-label-is-still = The sketch in { $label } is still updating. Wait for it to finish, then { $then }.
# in pdm_save_blocker, passed to with_key
ui-pdm-docs-exit-sketch = Exit Sketch
# in pdm_save_blocker, passed to Some
ui-pdm-docs-label-is-open-exit-or-discard = { $label } is still open. Use { $exit } or Discard, then { $then }.
# in pdm_save_blocker, passed to map
ui-pdm-docs-title-is-open-ok-or-cancel = { $title } is still open. Click OK or Cancel, then { $then }.
# in pdm_rename, passed to Failed
ui-pdm-docs-rename = Rename
# in pdm_save_then, passed to Err
ui-pdm-docs-not-signed-in = Not signed in
# in pdm_save_failed, passed to pdm_not_sent
ui-pdm-docs-it-was-not-saved-and-what = Only the saved file can be committed. Save it, then try again.
# in pdm_not_sent, passed to add
ui-pdm-docs-name-was-not-added-to-imbrex = { $name } was not added to { -pdm }
# in pdm_not_sent, passed to else
ui-pdm-docs-name-was-not-committed = { $name } was not committed
# in pdm_watch_sending, passed to pdm_not_sent
ui-pdm-docs-its-save-had-not-finished-after = The file was still being saved after { $waited } seconds. Try again when its tab shows that it is saved.
# in pdm_commit_now
ui-pdm-docs-it-is-not-in-imbrex-now = This item is no longer in { -pdm }. Your work is saved.
# in pdm_commit_now, passed to pdm_not_sent
ui-pdm-docs-its-branch-is-not-locked-on = The branch is no longer locked on this computer. Your work is saved.
# in pdm_commit_now
ui-pdm-docs-committed-v-number = Committed v{ $number }
# in pdm_commit_now, passed to say_status: committed, and its branch
# unlocked with it
ui-pdm-docs-committed-v-number-the-branch-is-unlocked = Committed v{ $number }. The branch is unlocked.
# in pdm_commit_now, passed to say_status
ui-pdm-docs-nothing-to-commit-the-file-is = Nothing to commit. The file has not changed.
# in pdm_commit_now
ui-pdm-docs-away-your-work-is-saved-commit = { $away }. Your work is saved. Commit it later.
# in pdm_add_now, passed to pdm_not_sent
ui-pdm-docs-it-was-not-saved-to-a = There is no saved file to commit.
# in pdm_add_now
ui-pdm-docs-adding-to-imbrex = Adding to { -pdm }…
# in pdm_add_now
ui-pdm-docs-added-to-imbrex-v1 = Added to { -pdm } as v1
# in pdm_add_now
ui-pdm-docs-away-your-work-is-saved-add-2 = { $away }. Your work is saved. Add it when { -pdm } responds.
# in pdm_item_twice, passed to unwrap_or_else
ui-pdm-docs-a-part = A part
# in pdm_moved_on_told, passed to unwrap_or_else
ui-pdm-docs-a-branch = A branch
# in pdm_moved_on_told, passed to toast
ui-pdm-docs-title-moved-on-from-another-of = { $title } was updated from another of your computers
# in pdm_moved_on_told, passed to Some
ui-pdm-docs-a-newer-version-was-committed-there = A newer version was committed there. Commit your changes here to continue from it. Your changes are saved as a separate file.
# in pdm_docs_notice
ui-pdm-docs-the-branch-was-unlocked-from-another-2 = The branch was unlocked from another of your computers while you had uncommitted changes here.
# in pdm_docs_notice
ui-pdm-docs-the-branch-was-deleted-from-another = The branch was deleted from another of your computers while you had uncommitted changes here.
# in pdm_docs_notice
ui-pdm-docs-the-branch-moved-on-from-another = The branch was updated from another of your computers while you had uncommitted changes here.
# in pdm_docs_notice, passed to toast
ui-pdm-docs-your-work-was-kept-aside = Your work was saved as a separate file
# in pdm_docs_notice, passed to Some
ui-pdm-docs-what-it-is-kept-here-open = { $what }. It is saved here. Open it to start a branch from it.
# in pdm_docs_notice, passed to unwrap_or_else
ui-pdm-docs-a-version = A version
# in pdm_docs_notice, passed to toast
ui-pdm-docs-title-n-in-the-store-was = The stored file of { $title }{ $n } was changed or damaged
# in pdm_docs_notice, passed to Some
ui-pdm-docs-its-file-differs-from-the-servers = The file does not match the server's record. It will be restored by a computer that has the correct one.
# in pdm_docs_notice
ui-pdm-docs-its-file-differed-from-the-servers = The file did not match the server's record. { -app } restored the correct one from this computer, and saved the other next to it for an admin to check.
# in pdm_docs_event, passed to unwrap_or_else
ui-pdm-docs-an-item = an item
# in pdm_docs_event
ui-pdm-docs-by-would-like-to-work-on = { $by } wants to work on { $t }.
# in pdm_docs_event: an ask ($said) and the message its sender wrote with it
ui-pdm-docs-said-and-message = { $said } “{ $message }”
# in pdm_docs_event, passed to pdm_toast_actions
ui-pdm-docs-by-asks-you-to-unlock-t = { $by } asked you to unlock { $t }
# in pdm_docs_event
ui-pdm-docs-commit = Commit…
# in pdm_docs_event
ui-pdm-docs-unlock = Unlock
# in pdm_docs_event
ui-pdm-docs-by-would-like-your-latest-work = { $by } wants to include your latest work on { $t } in a release.
# in pdm_docs_event, passed to pdm_toast_actions
ui-pdm-docs-by-asks-you-to-commit-t = { $by } asked you to commit { $t }
# in pdm_docs_event
ui-pdm-docs-lock = Lock
# in pdm_docs_event
ui-pdm-docs-open = Open
# in pdm_docs_event, passed to pdm_toast_actions
ui-pdm-docs-t-is-unlocked = { $t } was unlocked
# in pdm_docs_event, passed to pdm_toast_actions
ui-pdm-docs-lock-it-now-to-carry-on = Lock it now to continue working on it.
# in pdm_docs_event, passed to say_status
ui-pdm-docs-name-was-deleted-its-document-closed = { $name } was deleted, so its tab was closed
# in pdm_copy_as_new, passed to ok_or
ui-pdm-docs-which-version = No version was given
# in pdm_copy_as_new, passed to unwrap_or_else
ui-pdm-docs-part = Part
# in pdm_copy_as_new, passed to pdm_say_failed
ui-pdm-docs-the-copy-could-not-be-written = The copy could not be created: { $e }
# in pdm_copy_as_new, passed to pdm_action_failed
ui-pdm-docs-no-copy-made = The copy could not be created
# in pdm_docs_command, passed to Err
ui-pdm-docs-open-it-to-commit-it-it = This is not open. Open it to commit it.
# in pdm_docs_command, passed to Err
ui-pdm-docs-that-document-is-not-open = That document is not open
# in refused_words, passed to line
ui-pdm-docs-line-l-of-its-script-message = line { $l } of its script: { $message }
# in refused_words, passed to line
ui-pdm-docs-its-script-message = its script: { $message }
# in pdm_add: a document's commit state, its first version made
ui-pdm-docs-added-to-imbrex-as-v1 = Added to { -pdm } as v1
# Start Editing's title where the document has no name to give
ui-pdm-docs-start-editing-it = Start editing it
# in pdm_outside_blocker: parts it uses whose files are not on this computer; $first is the first's name, $more how many more
ui-pdm-docs-first-cannot-be-found-on-this = { $more ->
    [0] { $first } could not be found on this computer. Locate it, then save.
   *[other] { $first } and { $more } more could not be found on this computer. Locate them, then save.
}
# in pdm_outside_blocker: what it uses that is not in the server; $first is the first's name, $more how many more
ui-pdm-docs-first-is-not-in-imbrex-yet = { $more ->
    [0] { $first } is not in { -pdm } yet. Add it too, or nobody else can open this.
   *[other] { $first } and { $more } more are not in { -pdm } yet. Add them too, or nobody else can open this.
}
# in pdm_open_work: New Sketch waiting for its plane, as what an Add accepts first
ui-pdm-docs-new-sketch = New Sketch
# in pdm_accept_open: $what is the tool's or sketch's name
ui-pdm-docs-what-could-not-be-accepted-its = { $what } could not be accepted, because its tab is not open
# in pdm_accept_open: a tool that makes nothing yet; $why says what it waits for
ui-pdm-docs-what-makes-nothing-yet-why = { $what } is not finished: { LOWER_FIRST($why) }, or use Cancel
# in pdm_accept_open: Exit Sketch stopped for a problem in the profile
ui-pdm-docs-what-has-a-problem-marked-in = There is a problem in { $what }. Fix the marked place, or press the button again to accept it anyway.
# in pdm_accept_open and pdm_accepted
ui-pdm-docs-what-could-not-be-accepted-why = { $what } could not be accepted: { $why }
# in pdm_ask_saved_work: why the work in a working copy was not read
ui-pdm-docs-imbrex-is-offline = { -pdm } is offline
# in pdm_go_on: on a tree's row whose tab was closed before it went
ui-pdm-docs-it-was-closed-before-it-went = Not uploaded, because its tab was closed
# in pdm_commit_now: on a Commit tree's row committed from another of the user's computers meanwhile
ui-pdm-docs-it-was-committed-from-another-computer = A newer version was committed from another computer. Commit this item by itself to continue.
