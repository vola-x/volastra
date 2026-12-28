### Text of crates/cad-ui/src/pdm_doc_views.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in tab_extra
ui-pdm-doc-views-adding-to-imbrex = Adding to { -pdm }
# in tab_extra, passed to else
ui-pdm-doc-views-committing = Committing
# in tab_extra, passed to add
ui-pdm-doc-views-adding = Adding…
# in tab_extra, passed to else
ui-pdm-doc-views-committing-2 = Committing…
# in tab_extra
ui-pdm-doc-views-from-n-changes-not-committed = From { $n }, with changes that are not committed
# in lock_tip, passed to unwrap_or_else
ui-pdm-doc-views-this-version = this version
# in lock_tip, passed to access
ui-pdm-doc-views-locked-by-you-click-to-unlock = Locked by you. Click to unlock.
# in lock_tip, passed to access
ui-pdm-doc-views-you-have-this-branch-locked-on = You have this branch locked on { $name }. Click to continue it here.
# in lock_tip, passed to access
ui-pdm-doc-views-name-has-this-branch-locked = { $name } has this branch locked
# in lock_tip, passed to access
ui-pdm-doc-views-n-is-committed-and-cannot-change = { $n } is committed and cannot be changed. Click to continue its branch or start a new one.
# in lock_tip, passed to unwrap_or_else
ui-pdm-doc-views-this-branch = this branch
# in lock_tip
ui-pdm-doc-views-not-locked-name-click-to-lock = Not locked: { $name }. Click to lock it and continue.
# in banner
ui-pdm-doc-views-you-have-this-branch-locked-on-2 = You have this branch locked on { $name }
# in banner, passed to btn
ui-pdm-doc-views-new-branch-from-v-unwrap-or = New Branch From v{ $unwrap_or }…
# in banner, passed to btn
ui-pdm-doc-views-carry-on-here = Continue Here
# in banner
ui-pdm-doc-views-name-has-locked-this-branch = Locked by { $name }
# in banner, passed to btn
ui-pdm-doc-views-ask-who-to-unlock = Ask { $who } to Unlock
# in banner, passed to btn
ui-pdm-doc-views-new-branch-from-label = New Branch From { $label }…
# in banner
ui-pdm-doc-views-released-label-level = Released { $label } · { $level }
# in commit_button, passed to changed
ui-pdm-doc-views-commit-your-changes-as-a-new = Commit your changes as a new version on your branch
# in commit_button
ui-pdm-doc-views-saving-it-and-sending-the-new = Saving the file and sending the new version to { -pdm }
# in commit_button, passed to else
ui-pdm-doc-views-nothing-changed-since-the-last-commit = Nothing changed since the last commit
# in open_locked, passed to n
ui-pdm-doc-views-open-locked-branch-v-n = Open Locked Branch (v{ $n })
# in open_locked, passed to n
ui-pdm-doc-views-open-locked-branch = Open Locked Branch
# in open_locked, passed to child
ui-pdm-doc-views-open-locked-branch-2 = Open locked branch:
# in popover, passed to unwrap_or_else
ui-pdm-doc-views-the-branch-it-comes-from = The branch this one started from
# in popover, passed to title
ui-pdm-doc-views-new-branch-from-what = New Branch From { $what }
# in popover, passed to own
ui-pdm-doc-views-locked-to-you-own-stays-as = Locked to you. { $own } is not changed.
# in popover, passed to own
ui-pdm-doc-views-locked-to-you = Locked to you.
# in popover, passed to child
ui-pdm-doc-views-branch-name = Branch name
# in popover, passed to input
ui-pdm-doc-views-what-is-it-for-e-g = What the branch is for, e.g. longer-flange
# in popover, passed to keep_lock_row
ui-pdm-doc-views-keep-name-locked = Keep { $name } locked
# in popover, passed to keep_lock_row
ui-pdm-doc-views-off-it-is-unlocked-and-anyone = When off, the branch is unlocked and anyone can lock it.
# in popover, passed to btn
ui-pdm-doc-views-start-branch = Start Branch
# in popover, passed to btn_off
ui-pdm-doc-views-name-the-branch-first = Name the branch first
# in popover, passed to title
ui-pdm-doc-views-unlock-and-throw-away-your-changes = Unlock and discard your changes?
# in popover, passed to muted
ui-pdm-doc-views-your-changes-since-v-n-are = Your changes since v{ $n } are not committed and will be lost.
# in popover, passed to btn
ui-pdm-doc-views-unlock-and-discard = Unlock and Discard
# in popover, passed to btn
ui-pdm-doc-views-commit = Commit…
# in popover, passed to muted
ui-pdm-doc-views-locked-since-since-you-see-its = Locked since { $since }. You see its last commit, v{ $n }, read-only.
# As locked-since-since-you-see-its, where nothing is committed on the branch yet
ui-pdm-doc-views-locked-since-nothing-committed-you-see = Locked since { $since }, with nothing committed yet. You see v{ $n }, the version it started from, read-only.
# in popover, passed to choice
ui-pdm-doc-views-new-branch-from-v-n = New Branch From v{ $n }…
# in popover, passed to choice
ui-pdm-doc-views-from-who-s-last-commit-locked = { $who }'s last commit, locked to you. It does not include changes { $who } has not committed.
# As from-who-s-last-commit-locked, where nothing is committed on the branch yet
ui-pdm-doc-views-from-where-the-branch-started = The version { $who }'s branch started from, locked to you. It does not include changes { $who } has not committed.
# in popover, passed to choice
ui-pdm-doc-views-who-gets-a-notice-from-you = { $who } will be notified, and you will be notified when the branch is unlocked.
# in popover, passed to choice
ui-pdm-doc-views-wait = Wait
# in popover
ui-pdm-doc-views-volastra-tells-you-when-it-is = { -app } will tell you when it is unlocked.
# in commit_dialog
ui-pdm-doc-views-commit-n-documents = { $n ->
    [one] Commit { $n } Document
   *[other] Commit { $n } Documents
}
# in commit_dialog
ui-pdm-doc-views-add-to-imbrex = Add to { -pdm }
# in commit_dialog, passed to unwrap_or_else
ui-pdm-doc-views-commit-2 = Commit
# in commit_dialog, passed to add
ui-pdm-doc-views-everyone-in-p-can-find-and = Everyone in { $p } can find and open it.
# in commit_dialog, passed to Some
ui-pdm-doc-views-esc = Esc
# in commit_dialog
ui-pdm-doc-views-commit-all = Commit All
# in change_rows, passed to child
ui-pdm-doc-views-saved-changes-since-its-version = Changes were saved since the last version
# in change_rows, passed to child
ui-pdm-doc-views-and-limit-more = and { $limit } more
# in commit_changes, passed to child
ui-pdm-doc-views-reading-what-changed-since-its-version = Checking what changed since the last version…
# in commit_one_body, passed to kind
ui-pdm-doc-views-a-new-part = A new part
# in commit_one_body, passed to kind
ui-pdm-doc-views-a-new-assembly = A new assembly
# in commit_one_body, passed to kind
ui-pdm-doc-views-a-new-drawing = A new drawing
# in commit_one_body, passed to child
ui-pdm-doc-views-its-first-version-locked-to-you = The first version, locked to you
# in commit_one_body, passed to field
ui-pdm-doc-views-title = Title
# in commit_one_body, passed to input
ui-pdm-doc-views-its-name = Name
# in commit_one_body, passed to field
ui-pdm-doc-views-part-number = Part number
# in commit_one_body, passed to field
ui-pdm-doc-views-project = Project
# in commit_one_body, passed to unwrap_or_else
ui-pdm-doc-views-your-branch = your branch
# in commit_one_body, passed to child
ui-pdm-doc-views-locked-by-you = Locked by you
# in commit_one_body, passed to child
ui-pdm-doc-views-branch-v-n-v-next = { $branch } · v{ $n } → v{ $next }
# in commit_one_body, passed to child
ui-pdm-doc-views-what-you-changed-since-v-n = Your changes since v{ $n }
# in commit_one_body, passed to child
ui-pdm-doc-views-message = Message
# in commit_one_body, passed to input
ui-pdm-doc-views-what-changed = What changed
# in commit_one_body, passed to keep_lock_row
ui-pdm-doc-views-keep-the-lock = Keep the lock
# in commit_all_body, passed to child
ui-pdm-doc-views-your-branch-v-n-v-next = your branch · v{ $n } → v{ $next }
# in commit_all_body, passed to changes
ui-pdm-doc-views-saved-changes = saved changes
# in commit_all_body, passed to changes
ui-pdm-doc-views-n-changes = { $n ->
    [one] { $n } change
   *[other] { $n } changes
}
# in commit_all_body, passed to child
ui-pdm-doc-views-changed-on-branches-you-have-locked = Changed, on branches you have locked · { $count }
# in commit_all_body, passed to all
ui-pdm-doc-views-select-none = Select None
# in commit_all_body, passed to else
ui-pdm-doc-views-select-all = Select All
# in commit_all_body, passed to child
ui-pdm-doc-views-join-nothing-to-commit-for-them = Nothing to commit in { $join }.
# in commit_all_body, passed to child. $to_string: how many
ui-pdm-doc-views-message-for-all-to-string = One message for all { $to_string ->
    [2] two
    [3] three
   *[other] { $to_string }
}
# in commit_all_body, passed to keep_lock_row
ui-pdm-doc-views-keep-the-locks = Keep the locks
# in commit_all_body, passed to keep_lock_row
ui-pdm-doc-views-off-they-are-unlocked-and-anyone = When off, the branches are unlocked and anyone can lock them.
# in delete_branch_dialog, passed to unwrap_or_else
ui-pdm-doc-views-the-branch = the branch
# in delete_branch_dialog, passed to versions
ui-pdm-doc-views-delete-name = Delete { $name }?
# in delete_branch_dialog, passed to versions
ui-pdm-doc-views-delete-name-and-its-n-versions = { $n ->
    [1] Delete { $name } and its version?
   *[other] Delete { $name } and its { $n } versions?
}
# in delete_branch_dialog
ui-pdm-doc-views-nothing-was-committed-on-it = Nothing has been committed on it.
# in delete_branch_dialog
ui-pdm-doc-views-nothing-was-started-from-it-and = { $n ->
    [1] No other branch was started from it, and its version was not released.
   *[other] No other branch was started from it, and none of its versions were released.
}
# in delete_branch_dialog, passed to child
ui-pdm-doc-views-its-work-not-committed-on-this = The uncommitted changes on this computer will also be lost.
# in delete_branch_dialog, passed to work
ui-pdm-doc-views-delete-and-lose-work = Delete and Lose Work
# in delete_branch_dialog, passed to else
ui-pdm-doc-views-delete-branch = Delete Branch
# in commit_dialog: under the button, where a sketch or a tool is open in what goes; $what is its name
ui-pdm-doc-views-what-will-be-accepted-first = { $what } is still open and will be accepted first
# in script_number: under an algorithmic part's part number, which is not typed
ui-pdm-doc-views-the-scripts-base-number = The script's base number
# in commit_one_body: over an algorithmic part's description, in its Add
ui-pdm-doc-views-description = Description
# in script_description: under an algorithmic part's description, which is not typed here
ui-pdm-doc-views-the-scripts-base-description = The script's base description
# in script_description: under Not given; base_description is the script's own word
ui-pdm-doc-views-add-a-base-description-line = Add a base_description line to the script
# in script_number and script_description: in place of an algorithmic part's part number or description, its script giving none
ui-pdm-doc-views-not-given = Not set
# in commit_dialog: under an Add's button, where a sketch or a tool is open in what goes; $what is its name, $p the project's
ui-pdm-doc-views-what-will-be-accepted-first-everyone = { $what } is still open and will be accepted first. Everyone in { $p } will be able to find and open this.
# in add_configurations: a single part's Add, over its configurations
ui-pdm-doc-views-configurations = Configurations
# in add_configurations: a Display Only configuration's row, where a number would be
ui-pdm-doc-views-no-part-number = No part number
# in add_configurations: a configuration's number field, empty: it uses the part's
ui-pdm-doc-views-the-parts-number = The part's number
# in add_configurations: beside a configuration's switch
ui-pdm-doc-views-display-only = Display Only
# the banner over the view of a committed version, or of a branch nobody has
# locked; its buttons start a branch or continue this one. $n: its number
ui-pdm-doc-views-v-n-is-committed = v{ $n } is committed
# the banner over a branch someone else has locked: what shows is the last
# version they committed, never their work since. $name: who; $n: its number
ui-pdm-doc-views-name-has-locked-this-branch-you-see = Locked by { $name }. You see v{ $n }, the last commit.
# As name-has-locked-this-branch-you-see, where nothing is committed on the
# branch yet: v{ $n } is the version it started from
ui-pdm-doc-views-locked-by-name-nothing-committed-you-see = Locked by { $name }, who has not committed anything yet. You see v{ $n }.
# on a release's tab beside its letter, while another version of the same part
# is open: the level it was released at
ui-pdm-doc-views-tab-production = Production
# As tab-production
ui-pdm-doc-views-tab-prototype = Prototype
# the tooltip of the branch on a tab, while another version of the same part is
# open. $name: the branch
ui-pdm-doc-views-tab-on-branch-name = Branch { $name }
