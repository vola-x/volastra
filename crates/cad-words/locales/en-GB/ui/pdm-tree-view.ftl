### Text of crates/cad-ui/src/pdm_tree_view.rs: the dialog of what goes to the server
### together, an Add's or a Commit's tree of what uses what. Each message's
### comment names the function it is in.

# in doing_words: what a row going says it is doing
ui-pdm-tree-view-opening = Opening…
# in doing_words
ui-pdm-tree-view-saving = Saving…
# in doing_words
ui-pdm-tree-view-measuring = Measuring…
# in doing_words: $p is the percent sent
ui-pdm-tree-view-uploading-p = Uploading { $p }%
# in doing_words and goes_words
ui-pdm-tree-view-committing = Committing…
# in doing_words and goes_words
ui-pdm-tree-view-adding = Adding…
# in pace_words: under the heading while the tree goes; $speed is how fast ("48 Mbps"), $left how long ("2 min")
ui-pdm-tree-view-speed-about-left-left = { $speed } · about { $left } left
# in pace_words
ui-pdm-tree-view-speed-working-out-the-time = { $speed } · calculating the time left
# in pace_words
ui-pdm-tree-view-about-left-left = About { $left } left
# in pace_words
ui-pdm-tree-view-working-out-the-time-left = Calculating the time left…
# in goes_words: a row's last column, a part whose file is not found
ui-pdm-tree-view-not-found = Not found
# in goes_words
ui-pdm-tree-view-added-as-v1 = Added as v1
# in goes_words
ui-pdm-tree-view-refused = Refused
# in goes_words: a row waiting for what it uses, which was refused
ui-pdm-tree-view-waits = Waits
# in goes_words: a row still to go, while the tree goes
ui-pdm-tree-view-pending = Pending
# in goes_words: a new item, before the tree goes
ui-pdm-tree-view-new = New
# in goes_words: $n is the version it became
ui-pdm-tree-view-committed-as-vn = Committed as v{ $n }
# in goes_words: a row committed with nothing to commit
ui-pdm-tree-view-no-changes = No changes
# in goes_words: a changed item left out of the commit
ui-pdm-tree-view-uses-latest-changes-kept = Uses the latest version · Your changes are kept
# in row: a new item's title field, empty
ui-pdm-tree-view-title = Title
# in row and tree_dialog: the part number field, empty, and its column's heading
ui-pdm-tree-view-part-number = Part number
# in row: the top row's project's tooltip
ui-pdm-tree-view-everything-under-it-goes-here = Everything under it is added to this project unless you change its row
# in row and group: a row's project that follows the item using it; $user is that item's name
ui-pdm-tree-view-as-user = As { $user }
# in row: a row's project chosen for it; $project is its user's project, $user the item using it
ui-pdm-tree-view-chosen-for-it-select-project = You chose this project. Select { $project } to use the same project as { $user } again.
# in row: a waiting row's tooltip
ui-pdm-tree-view-it-waits-for-what-it-uses = Waiting for an item it uses, which could not be sent
# in row: under a row's pill, a sketch or a tool open in it; $what is its name
ui-pdm-tree-view-what-will-be-accepted = { $what } will be accepted
# in row: a part not found
ui-pdm-tree-view-locate = Locate…
# in tick_cell: why a new item's box cannot be cleared
ui-pdm-tree-view-label-is-not-in-imbrex-yet = { $label } is not in { -pdm } yet, so it must be added
# in follows_mark: a changed item that follows its branch; $user is the item that uses it
ui-pdm-tree-view-user-uses-the-latest-version-of = { $user } uses the latest version of { $label }, so it will use this change once you commit it
# in note_mark
ui-pdm-tree-view-has-a-note-of-its-own = Has its own note
# in tree_dialog: the heading while the tree goes; $added of $new have gone
ui-pdm-tree-view-syncing-to-imbrex-added-of = Syncing to { -pdm }: { $added } of { $new }
# in tree_dialog: a Commit's heading; $top is the item committed
ui-pdm-tree-view-top-and-what-changed-in-it = { $top } and the changed items it uses
# in tree_dialog: under it; $kind is drawing or assembly
ui-pdm-tree-view-all-modified-parts-utilised-by = Every changed part used by the { $kind ->
    [drawing] drawing
   *[assembly] assembly
} will be included in the commit. Clear a box to leave one out.
# in tree_dialog: a drawing's Add's heading
ui-pdm-tree-view-top-and-its-models = { $top } and its models
# in tree_dialog: an assembly's Add's heading
ui-pdm-tree-view-top-and-its-components = { $top } and its components
# in tree_dialog: under it, a drawing of parts alone
ui-pdm-tree-view-count-parts = { $count ->
    [one] { $count } part.
   *[other] { $count } parts.
}
# in tree_dialog: under it
ui-pdm-tree-view-assemblies-totalling-parts = { $assemblies ->
    [one] { $assemblies } assembly
   *[other] { $assemblies } assemblies
} totalling { $parts ->
    [one] { $parts } part
   *[other] { $parts } parts
}.
# in tree_dialog: the dialog's head, shown in capitals
ui-pdm-tree-view-commit = Commit
# in tree_dialog: the dialog's head, shown in capitals
ui-pdm-tree-view-add-to-imbrex = Add to { -pdm }
# in tree_dialog: a drawing's Add's hint
ui-pdm-tree-view-a-new-item-goes-into-the-drawing = Each new item is added to the project of the drawing or assembly that uses it. You can change the project on its row.
# in tree_dialog: an assembly's Add's hint
ui-pdm-tree-view-a-new-item-goes-into-the-assembly = Each new item is added to the project of the assembly that uses it. You can change the project on its row.
# in tree_dialog: a switch
ui-pdm-tree-view-hide-unchanged = Hide unchanged
# in tree_dialog: a column's heading
ui-pdm-tree-view-item = Item
# in tree_dialog and group: a column's heading, and a new item's project in a Commit's group
ui-pdm-tree-view-project = Project
# in tree_dialog: a Commit's column's heading
ui-pdm-tree-view-version = Version
# in tree_dialog: an Add's column's heading
ui-pdm-tree-view-goes-as = Added as
# in tree_dialog: a row refused; $went is committed or added
ui-pdm-tree-view-name-was-not-went-why = { $name } was not { $went ->
    [committed] committed
   *[added] added
}: { $why }
# in tree_dialog: the footer while the tree goes
ui-pdm-tree-view-your-work-is-saved-closing-this = Your work is saved. If you close this, the rest continues, and you will be told when it is finished.
# in tree_dialog: the footer's button
ui-pdm-tree-view-close = Close
# in tree_dialog: the button while a Commit's tree goes; $at of $new have gone
ui-pdm-tree-view-committing-at-of-new = Committing { $at } of { $new }…
# in tree_dialog: the button while an Add's tree goes
ui-pdm-tree-view-adding-at-of-new = Adding { $at } of { $new }…
# in tree_dialog: the button's tooltip while it goes
ui-pdm-tree-view-adding-wait-for-it = Adding. Wait until it finishes.
# in tree_dialog: the footer once a Commit's tree went
ui-pdm-tree-view-what-went-stays = The items that were committed are kept
# in tree_dialog: the footer once an Add's tree went
ui-pdm-tree-view-what-was-added-stays = The items that were added are kept
# in tree_dialog: the footer once a Commit's tree went, some refused
ui-pdm-tree-view-what-went-stays-what-uses = The items that were committed are kept. Items that use a failed one are waiting for it.
# in tree_dialog: the footer once an Add's tree went, some refused
ui-pdm-tree-view-what-was-added-stays-what = The items that were added are kept. Items that use a failed one are waiting for it.
# in tree_dialog: the button once the tree went, some refused
ui-pdm-tree-view-try-again = Try Again
# in tree_dialog: a Commit's button; $c is how many are committed
ui-pdm-tree-view-commit-c = Commit { $c }
# in tree_dialog: a Commit's button that only adds; $a is how many are added
ui-pdm-tree-view-add-a = Add { $a }
# in tree_dialog: a Commit's button that commits $c and adds $a
ui-pdm-tree-view-commit-c-add-a = Commit { $c }, Add { $a }
# in tree_dialog: an Add's button
ui-pdm-tree-view-add-count-items = { $count ->
    [one] Add { $count } Item
   *[other] Add { $count } Items
}
# in tree_dialog: the footer, a part not found
ui-pdm-tree-view-nothing-goes-until-all-of-it = Locate the missing parts first
# in tree_dialog: beside what the part numbers of configurations keep from going
ui-pdm-tree-view-go-to-configurations = Go to Configurations
# in message: a Commit's message's heading
ui-pdm-tree-view-commit-message = Commit message
# in message and group: the message field, empty, and what changed with no version read
ui-pdm-tree-view-what-changed = What changed
# in group: no row selected
ui-pdm-tree-view-select-an-item-to-add-a = Select an item to add a note to it.
# in group: a new item's changes' heading
ui-pdm-tree-view-new-to-imbrex = New to { -pdm }
# in group: $n is the version it was
ui-pdm-tree-view-what-changed-since-vn = What changed since v{ $n }
# in group: a new item's change
ui-pdm-tree-view-added-from-its-file = Added from its file
# in group: a row's note's heading
ui-pdm-tree-view-commit-message-optional = Commit message (optional)
# in group: the note field, empty
ui-pdm-tree-view-anything-that-applies-to-name = Notes that only apply to { $name }
# in keep_locks
ui-pdm-tree-view-keep-the-locks = Keep the locks
