### Text of crates/cad-ui/src/pdm_pane.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in render
ui-pdm-pane-this-assembly = This Assembly
# in render
ui-pdm-pane-this-drawing = This Drawing
# in render
ui-pdm-pane-this-part = This Part
# in render, passed to new
ui-pdm-pane-browse = Browse
# in mismatch, passed to btn
ui-pdm-pane-check-again = Check Again
# in mismatch
ui-pdm-pane-open-imbrex = Open { -pdm }
# in shared, passed to Own
ui-pdm-pane-report = Report
# in shared_sketch, passed to Own
ui-pdm-pane-sketch = Sketch
# in this_part
ui-pdm-pane-open-a-part-assembly-or-drawing = Open a part, assembly or drawing to see it in { -pdm }
# in this_part
ui-pdm-pane-not-in-imbrex = Not in { -pdm }
# in this_part: under its name while its Add goes
ui-pdm-pane-adding-to-imbrex-now = Adding to { -pdm }
# in this_part
ui-pdm-pane-saved-in-p-add-it-to = Saved in { $p }. Add it to { -pdm } for versions and locks.
# in this_part
ui-pdm-pane-not-saved-yet-add-it-to = Not saved yet. Add it to { -pdm } for versions and locks.
# in this_part: its file is in the cache, whose folder is never shown
ui-pdm-pane-add-it-to-imbrex-for-versions = Add it to { -pdm } for versions and locks
# in this_part, passed to child
ui-pdm-pane-you-are-in-no-project-yet = You are not in a project yet. Ask an admin to add you to one.
# in this_part
ui-pdm-pane-add-to-imbrex = Add to { -pdm }…
# in this_part
ui-pdm-pane-saving-it-and-sending-the-new = Saving the file and sending the new version to { -pdm }
# in this_part, passed to btn_off
ui-pdm-pane-nothing-changed-since-the-last-commit = Nothing changed since the last commit
# in this_part, passed to release_btn
ui-pdm-pane-release = Release…
# in this_part
ui-pdm-pane-branch-name-v-n-else = { $branch_name } · v{ $n }{ $else }
# in this_part, passed to changed
ui-pdm-pane-changed = {" "}· changed
# in this_part
ui-pdm-pane-branch-name-v-n-on-name = { $branch_name } · v{ $n } · on { $name }
# in this_part, passed to Some
ui-pdm-pane-you-have-this-branch-locked-on = You have this branch locked on { $name }. You can continue here from v{ $n }. Uncommitted work on { $name } is not affected.
# in this_part, passed to btn
ui-pdm-pane-carry-on-here = Continue Here
# in this_part, passed to btn
ui-pdm-pane-new-branch-from-v-n = New Branch From v{ $n }…
# in this_part
ui-pdm-pane-who-s-branch-v-n-read = { $who }'s branch · v{ $n } · read-only
# in this_part, passed to Some
ui-pdm-pane-name-has-had-this-branch-locked = { $name } has had this branch locked since { $now_ms }. To work at the same time, start a branch from v{ $n }, their last commit.
# As name-has-had-this-branch-locked, where nothing is committed on the branch yet
ui-pdm-pane-name-has-it-locked-nothing-committed = { $name } has had this branch locked since { $now_ms } and has not committed anything yet. To work at the same time, start a branch from v{ $n }, the version it started from.
# in this_part, passed to btn
ui-pdm-pane-ask-who-to-unlock = Ask { $who } to Unlock
# in this_part
ui-pdm-pane-released-at-a-a-release-never = Released { $at }{ $a }. A release never changes.
# in this_part, passed to map
ui-pdm-pane-approved-by-a = , approved by { $a }
# in this_part, passed to btn
ui-pdm-pane-new-branch-from-label = New Branch From { $label }…
# in this_part
ui-pdm-pane-v-n-released-label = v{ $n } · released { $label }
# in this_part
ui-pdm-pane-open-locked-branch = Open Locked Branch
# in this_part
ui-pdm-pane-carry-on = Continue
# in this_part
ui-pdm-pane-new-branch = New Branch…
# in this_part
ui-pdm-pane-branch-name-v-n = { $branch_name } · v{ $n }
# in this_part, passed to child
ui-pdm-pane-not-locked = Not locked
# in this_part, passed to Main
ui-pdm-pane-main-v-n = main · v{ $n }
# in this_part, passed to else
ui-pdm-pane-v-n-committed = v{ $n } · committed
# in this_part, passed to unwrap_or_else
ui-pdm-pane-v-n-is-committed-and-cannot = v{ $n } is committed and cannot be changed.
# in this_part, passed to new
ui-pdm-pane-all = All
# in this_part, passed to new
ui-pdm-pane-revisions = Revisions
# in this_part, passed to new
ui-pdm-pane-releases = Releases
# in this_part, passed to heading
ui-pdm-pane-versions = Versions
# in this_part, passed to child
ui-pdm-pane-open-item-page = Open Item Page
# in library, passed to scope
ui-pdm-pane-no-project-yet = No project yet
# in library, passed to scope
ui-pdm-pane-loading = Loading…
# in library, passed to scope
ui-pdm-pane-nothing-matches-with-the-filters-on = Nothing was found. Try removing a filter.
# in library, passed to scope
ui-pdm-pane-nothing-passes-the-filters = Nothing matches the filters
# in library, passed to scope
ui-pdm-pane-no-items-yet = No items yet
# in library, passed to scope
ui-pdm-pane-searching = Searching…
# in library, passed to scope
ui-pdm-pane-nothing-matches-in-project-name = Nothing was found in { $project_name }
# in library, passed to scope
ui-pdm-pane-nothing-matches = Nothing was found
# in library, passed to btn
ui-pdm-pane-clear-filters = Clear Filters
# in library, passed to child
ui-pdm-pane-the-first-count-of-n-type = Showing the first { $count } of { $n }. Type to narrow them down.
# in library, passed to heading
ui-pdm-pane-in-other-projects = In other projects
# in library, passed to else
ui-pdm-pane-n-items = { $n ->
    [one] { $n } item
   *[other] { $n } items
}
# in library, passed to input
ui-pdm-pane-search-titles-part-numbers-properties = Search titles, part numbers, properties
# in library, passed to project
ui-pdm-pane-project-name-all-folders = { $project_name } · all folders
# in library, passed to project
ui-pdm-pane-all-projects = All projects
# in filter_button, passed to AnyElement
ui-pdm-pane-filters-on-said = Filters on: { $said }
# in insert_dialog
ui-pdm-pane-import-from-imbrex = Import from { -pdm }
# in insert_dialog
ui-pdm-pane-import = Import
# in insert_dialog
ui-pdm-pane-brings-in-the-bodies-of-its = Copies in the bodies of its newest release, or of its newest version if it has not been released
# in insert_dialog
ui-pdm-pane-pick-a-part-first = Select a part first
# in insert_dialog
ui-pdm-pane-insert-from-imbrex = Insert from { -pdm }
# in insert_dialog
ui-pdm-pane-insert = Insert
# in insert_dialog
ui-pdm-pane-a-released-part-stays-on-its = A released part stays at that release. A part that has not been released follows its branch.
# in insert_dialog
ui-pdm-pane-pick-a-part-or-an-assembly = Select a part or an assembly first
# in selected_card
ui-pdm-pane-opening = Opening…
# in selected_card
ui-pdm-pane-opened = Opened
# in selected_card
ui-pdm-pane-open = Open
# in selected_card, passed to btn
ui-pdm-pane-item-page = Item Page
# in commit_status, passed to line
ui-pdm-pane-nothing-changed-since-v-n = Nothing changed since v{ $n }.
# in commit_status, passed to line
ui-pdm-pane-done-nothing-changed-since = { $done }. Nothing changed since.
# in commit_status, passed to line
ui-pdm-pane-saving-and-committing-v-next = Saving and committing v{ $next }…
# in commit_status
ui-pdm-pane-changed-since-v-n-saved-and = Saved changes since v{ $n } have not been committed yet.
# in commit_status
ui-pdm-pane-k-changes-since-v-n-not = { $k ->
    [one] { $k } change since v{ $n } that is not committed:
   *[other] { $k } changes since v{ $n } that are not committed:
}
# in adding_block: an assembly's Add, how many of its items are in
ui-pdm-pane-added-of-added = { $added } of { $of } added
# in adding_block: a part of an assembly's Add, its turn not come yet
ui-pdm-pane-waiting = Waiting
# in adding_block: its file going up, the share sent
ui-pdm-pane-uploading-p = Uploading { $p }%
# in adding_block: under the bar, the bytes sent of all
ui-pdm-pane-done-of-total = { $done } of { $total }
# in adding_block: as above, with the time left
ui-pdm-pane-done-of-total-left = { $done } of { $total } · { $left } left
# in adding_block: opens the assembly's Add at where it is
ui-pdm-pane-show-progress = Show Progress
