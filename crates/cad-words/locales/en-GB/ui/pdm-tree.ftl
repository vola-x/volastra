### Text of crates/cad-ui/src/pdm_tree.rs: what goes to the server together, an Add's or
### a Commit's tree of what uses what. Each message's comment names the function
### it is in.

# in Tree::fixed: why the top row's box cannot be cleared; $label is its name
ui-pdm-tree-label-is-what-is-being-committed = { $label } is the item you are committing, so it cannot be left out
# in Tree::fixed: why a changed item's box cannot be cleared; $new is the new item it uses
ui-pdm-tree-label-uses-new-which-is-not = { $label } uses { $new }, which is not in { -pdm } yet, so it must also be committed
# in harness_tree_transfers (a debug command): no tree open
ui-pdm-tree-no-add-to-imbrex-is-open = The Add to { -pdm } window is not open
# in pdm_tree_waits: an alert's title, another tree is going; $going is its top item
ui-pdm-tree-wait-for-going-to-finish = Wait for { $going } to finish
# in pdm_tree_waits: under it; $what is committed or added, $then the reader's own button, commit or add, $name what the reader asked to send
ui-pdm-tree-going-and-what-it-uses-are = { $going } and the items it uses are being { $what ->
    [committed] committed
   *[added] added to { -pdm }
}. { $then ->
    [commit] Commit
   *[add] Add
} { $name } when that has finished.
# in pdm_tree_waits: the alert's button
ui-pdm-tree-show-progress = Show Progress
# in pdm_tree_ask_work: why the work in a working copy was not read
ui-pdm-tree-imbrex-is-offline = { -pdm } is offline
# in pdm_tree_kept_words: a row kept as it is, its working copy with nothing to commit; $n is its version's number
ui-pdm-tree-vn-no-changes = v{ $n }, no changes
# in pdm_tree_kept_words: a row kept at its revision; $label is the revision's
ui-pdm-tree-rev-label-as-it-is = Rev { $label }, not changed
# in pdm_tree_kept_words: a row kept at its version
ui-pdm-tree-vn-as-it-is = v{ $n }, not changed
# in pdm_tree_kept_words: a row kept, its version not read
ui-pdm-tree-as-it-is = Not changed
# in pdm_tree_commit_words: how much changed in an item committed
ui-pdm-tree-count-changes = { $count ->
    [one] { $count } change
   *[other] { $count } changes
}
# in pdm_tree_commit_words: work saved before and not open here, so not counted
ui-pdm-tree-saved-changes = saved changes
# in pdm_tree_commit_words: the version an item will be, and what changed; $changes: count-changes or saved-changes
ui-pdm-tree-vn-changes = v{ $v } · { $changes }
# in pdm_tree_commit_words: as above, its versions not read
ui-pdm-tree-new-version-changes = New version · { $changes }
# in pdm_tree_blocker_early: what keeps the tree from going (said above its buttons)
ui-pdm-tree-reading-what-changed-in-name = Checking what changed in { $name }. Wait a moment.
# in pdm_tree_blocker_early: what changed in an item was not read; $why the reason
ui-pdm-tree-could-not-read-whether-name-changed = Unable to check whether { $name } has changed: { NO_STOP($why) }. Close this and commit again.
# in pdm_tree_blocker_early: as above, offline
ui-pdm-tree-could-not-read-whether-name-offline = Unable to check whether { $name } has changed: { NO_STOP($why) }. Commit when { -pdm } is available again.
# in pdm_tree_blocker_early: a Commit with nothing to commit
ui-pdm-tree-nothing-to-commit-no-changes-since = Nothing to commit. There are no changes since the last version.
# in pdm_tree_blocker_early: a part whose file is not found; $user is the item that uses it
ui-pdm-tree-label-cannot-be-found-on-this = { $label } could not be found on this computer. Locate it or delete it from { $user }, then add them.
# in pdm_tree_blocker_early: a new item with no title
ui-pdm-tree-give-each-new-item-a-title = Type a title for each new item
# in pdm_tree_numbers_blocker: an assembly that uses a body of a part on its own, where the part says the body is a piece of it; $title is the assembly's
ui-pdm-tree-make-body-of-part-its-own = { $title } uses { $body } of { $part } separately, so it must be its own part. Open { $part } and choose Role › Its Own Part for { $body }.
# in pdm_tree_numbers_blocker: several items with configurations that share a part number; $titles: few_names_text
ui-pdm-tree-give-each-configuration-its-own = Give each configuration its own part number in { $titles }
# in pdm_tree_numbers_blocker: the server asked who has the part numbers
ui-pdm-tree-checking-the-part-numbers-with = Checking the part numbers with { -pdm }…
# in pdm_tree_numbers_blocker: two new items given one part number; $a and $b are their names, $n the number
ui-pdm-tree-a-and-b-are-both-given = { $a } and { $b } have the same part number, '{ $n }'. Each part number must be unique.
# in pdm_tree_unsaid: on the greyed button, no commit message written
ui-pdm-tree-write-a-commit-message-each = Write a commit message
# in pdm_tree_go_configurations
ui-pdm-tree-no-parts-configurations-need-a = No configurations need a part number
# in pdm_tree_go_configurations
ui-pdm-tree-that-part-has-no-file = That part does not have a file to open
# in pdm_tree_checking_words: a drawing's tree reading its models
ui-pdm-tree-reading-the-drawings-models-done = Reading the models in the drawing: { $done } of { $all }
# in pdm_tree_checking_words: parts of several bodies read to check their numbers
ui-pdm-tree-checking-part-numbers-done-of = Checking part numbers: { $done } of { $all }
# in pdm_tree_command: a row's command with no row named
ui-pdm-tree-select-an-item = Select an item
# in pdm_tree_command: Project with no project named
ui-pdm-tree-select-a-project = Select a project
# in pdm_tree_command: Locate with no row named
ui-pdm-tree-select-the-part-to-locate = Select the part to locate
# in pdm_tree_command: Locate of a drawing's model that is found
ui-pdm-tree-label-is-found-already = { $label } has already been found
# in pdm_tree_command: Locate of a part inside a sub-assembly
ui-pdm-tree-label-is-inside-a-sub-assembly = { $label } is inside a sub-assembly. Open that sub-assembly and locate it there.
# in pdm_tree_start: on a row that did not go
ui-pdm-tree-it-was-never-saved-to = This item was never saved to a file
# in pdm_tree_ready: on a row that did not go
ui-pdm-tree-it-could-not-be-opened = This item could not be opened
# in pdm_tree_finish: a toast's detail, a Commit's tree that went
ui-pdm-tree-count-items-were-committed = { $count ->
    [one] { $count } item was committed.
   *[other] { $count } items were committed.
}
# in pdm_tree_finish: a toast's detail, an Add's tree that went, or a Commit's that only added
ui-pdm-tree-count-items-were-added = { $count ->
    [one] { $count } item was added.
   *[other] { $count } items were added.
}
# in pdm_tree_finish: a toast's detail, a Commit's tree that committed $count and added $added
ui-pdm-tree-count-items-were-committed-and = { $count ->
    [one] { $count } item was committed and { $added } added.
   *[other] { $count } items were committed and { $added } added.
}
# in pdm_tree_finish: a toast's title, a Commit's tree that went; $top is its top item
ui-pdm-tree-top-and-what-changed-in-it = { $top } and the changed items it uses were committed
# in pdm_tree_finish: a toast's title, a drawing's Add that went
ui-pdm-tree-top-and-its-models-were-added = { $top } and its models were added to { -pdm }
# in pdm_tree_finish: a toast's title, an assembly's Add that went
ui-pdm-tree-top-and-its-components-were-added = { $top } and its components were added to { -pdm }
