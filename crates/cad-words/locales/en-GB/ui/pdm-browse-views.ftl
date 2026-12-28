### Text of crates/cad-ui/src/pdm_browse_views.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in bookmark_sub
ui-pdm-browse-views-smart-bookmark = Smart Bookmark
# in bookmark_sub, passed to n
ui-pdm-browse-views-n-bookmarks-items = { $n ->
    [one] { $n } bookmark · { $items }
   *[other] { $n } bookmarks · { $items }
}
# in title_row, passed to btn
ui-pdm-browse-views-new-bookmark = New Bookmark…
# in offline_or, passed to last_heard
ui-pdm-browse-views-as-the-server-last-said-at = From the last time the server responded, at { $at }
# in offline_or, passed to last_heard
ui-pdm-browse-views-as-the-server-last-said = From the last time the server responded
# in list_body
ui-pdm-browse-views-loading = Loading…
# in project_page, passed to else
ui-pdm-browse-views-bookmarks-items-in-none-of-them = { $bookmarks } · { $items } without a bookmark
# in project_page, passed to then
ui-pdm-browse-views-in-none-of-its-bookmarks-count = Not in a bookmark · { $count }
# in project_page
ui-pdm-browse-views-no-items-yet-commit-a-part = There are no items yet. Commit a part to add it here.
# in project_page, passed to searching
ui-pdm-browse-views-nothing-matches = Nothing was found
# in project_page, passed to else
ui-pdm-browse-views-every-item-here-is-in-a = Every item here is in a bookmark
# in project_page, passed to list_frame
ui-pdm-browse-views-search-name = Search { $name }
# in bookmark_page, passed to loaded
ui-pdm-browse-views-this-bookmark-is-gone = This bookmark no longer exists
# in bookmark_page, passed to else
ui-pdm-browse-views-nothing-in-it-yet-drag-items = This is empty. Drag items here.
# in search_page
ui-pdm-browse-views-smart-bookmark-in-project-else = Smart Bookmark in { $project }{ $else }
# in search_page, passed to changed
ui-pdm-browse-views-changed-not-saved = {" "}· changed, not saved
# in search_page
ui-pdm-browse-views-search = Search
# in search_page
ui-pdm-browse-views-every-project-you-are-in-pdm = Every project you are in · { $pdm }
# in search_page
ui-pdm-browse-views-save-changes = Save Changes
# in search_page
ui-pdm-browse-views-save-as-smart-bookmark = Save as Smart Bookmark…
# in search_page, passed to btn
ui-pdm-browse-views-clear = Clear
# in search_page, passed to found
ui-pdm-browse-views-searching = Searching…
# in search_page, passed to child
ui-pdm-browse-views-best-match-first = Best match first
# in search_page, passed to list_body
ui-pdm-browse-views-nothing-matches-take-a-filter-off = Nothing was found. Try removing a filter.
# in search_page, passed to input
ui-pdm-browse-views-title-part-number-or-property-in = Searches titles, part numbers and properties in every project
# in versions_word, passed to v
ui-pdm-browse-views-as-it-opens-now = As it would open now
# in bom_page, passed to unwrap_or_else
ui-pdm-browse-views-the-assembly = The assembly
# in bom_page, passed to unwrap_or_else
ui-pdm-browse-views-this-version = this version
# in bom_page, passed to Div
ui-pdm-browse-views-as-committed-in-vname = As committed in { $vname }
# in bom_page, passed to released
ui-pdm-browse-views-as-released-at-r = As released at { $r }
# in bom_page, passed to released
ui-pdm-browse-views-as-released-not-released = As released (not released)
# in bom_page, passed to unwrap_or_else
ui-pdm-browse-views-back = Back
# in bom_page, passed to new
ui-pdm-browse-views-indented = Indented
# in bom_page, passed to new
ui-pdm-browse-views-flat = Flat
# in bom_page, passed to child
ui-pdm-browse-views-versions = Versions
# in bom_page
ui-pdm-browse-views-each-line-as-the-assembly-would = Shows the versions the assembly would open now, including the latest where an item follows main or a branch
# in bom_page
ui-pdm-browse-views-each-line-at-the-version-vname = Shows the versions that { $vname } was committed with. ↑ marks a newer release.
# in bom_page, passed to mode
ui-pdm-browse-views-what-the-release-froze-exact-versions = The exact versions that were released. They never change.
# in bom_page
ui-pdm-browse-views-it-holds-no-imbrex-items-yet = This does not contain any { -pdm } items yet
# in page_name, passed to unwrap_or_else
ui-pdm-browse-views-bookmark = Bookmark
# in page_name, passed to page
ui-pdm-browse-views-recent = Recent
# in page_name, passed to page
ui-pdm-browse-views-locked-by-me = Locked by me
# in page_name, passed to unwrap_or_else
ui-pdm-browse-views-item = Item
# in bom_table, passed to head
ui-pdm-browse-views-title = Title
# in bom_table, passed to head
ui-pdm-browse-views-rev = Rev
# in bom_table, passed to head
ui-pdm-browse-views-state = State
# in bom_table, passed to head
ui-pdm-browse-views-qty = Qty
# in bom_table, passed to head
ui-pdm-browse-views-material = Material
# in bom_table, passed to head
ui-pdm-browse-views-mass = Mass
# in mark_button
ui-pdm-browse-views-bookmark-title = Bookmark { $title }…
# in mark_button, passed to else
ui-pdm-browse-views-in-join-bookmark = In { $join }: Bookmark…
# in marks_section, passed to child
ui-pdm-browse-views-bookmark-2 = Bookmark…
# in marks_section, passed to heading
ui-pdm-browse-views-bookmarks-count = Bookmarks · { $count }
# in marks_section, passed to child
ui-pdm-browse-views-in-no-bookmark-it-shows-at = Not in a bookmark. It is shown at the top of { $project }.
# in bookmarks_popover, passed to project
ui-pdm-browse-views-name-its-project = { $name } · its project
# in bookmarks_popover
ui-pdm-browse-views-no-bookmarks-yet = No bookmarks yet.
# in bookmarks_popover, passed to else
ui-pdm-browse-views-no-bookmark-is-called-that = There is no bookmark with that name
# in bookmarks_popover, passed to child
ui-pdm-browse-views-bookmark-title-in = Bookmark { $title } in
# in bookmarks_popover, passed to child
ui-pdm-browse-views-the-item-stays-in-project = The item stays in { $project }.
# in bookmarks_popover, passed to input
ui-pdm-browse-views-find-a-bookmark = Find a bookmark
# in bookmarks_popover, passed to child
ui-pdm-browse-views-the-projects-you-edit = The projects you edit
# in bookmarks_popover, passed to btn
ui-pdm-browse-views-done = Done
# in bookmark_dialog, passed to unwrap_or_else
ui-pdm-browse-views-the-bookmark = The bookmark
# in bookmark_dialog
ui-pdm-browse-views-new-bookmark-2 = New Bookmark
# in bookmark_dialog
ui-pdm-browse-views-in-project-items-in-it-stay = The bookmark is in { $project }. Items in it stay in their own projects.
# in bookmark_dialog, passed to parent
ui-pdm-browse-views-project-s-top = { $project }’s top
# in bookmark_dialog
ui-pdm-browse-views-make = Make
# in bookmark_dialog
ui-pdm-browse-views-rename-bookmark = Rename { $bookmark }
# in bookmark_dialog
ui-pdm-browse-views-rename = Rename
# in bookmark_dialog
ui-pdm-browse-views-delete-bookmark = Delete { $bookmark }?
# in bookmark_dialog
ui-pdm-browse-views-too-the-items-in-it-are = { $too }The items in it will not be deleted.
# in bookmark_dialog, passed to under
ui-pdm-browse-views-the-n-bookmarks-inside-it-go = { $n ->
    [1] The bookmark inside it will also be deleted.{" "}
   *[other] The { $n } bookmarks inside it will also be deleted.{" "}
}
# in bookmark_dialog
ui-pdm-browse-views-delete = Delete
# in bookmark_dialog
ui-pdm-browse-views-save-as-smart-bookmark-2 = Save as Smart Bookmark
# in bookmark_dialog
ui-pdm-browse-views-it-runs-the-search-again-each = The search is run again each time you open it.
# in bookmark_dialog
ui-pdm-browse-views-save = Save
# in bookmark_dialog, passed to child
ui-pdm-browse-views-in-project = In project
# in bookmark_dialog, passed to child
ui-pdm-browse-views-everyone-in-the-project-sees-it = Everyone in the project can see it, but only the items they have access to.
# in bookmark_dialog, passed to input
ui-pdm-browse-views-its-name = Name
# in search_page, passed to push_str
ui-pdm-browse-views-the-best-count-shown = {" "}· showing the best { $count }
# in bom_page, passed to header
ui-pdm-browse-views-bill-of-materials = Bill of Materials
# in search_page, passed to push_str
ui-pdm-browse-views-in-projects = {" "}in { $projects }
# How many items, in the browse list. $n: how many, a number.
ui-pdm-browse-views-n-items = { $n ->
    [one] { $n } item
   *[other] { $n } items
}
# How many projects the items found are in. $n: how many, a number.
ui-pdm-browse-views-n-projects = { $n ->
    [one] { $n } project
   *[other] { $n } projects
}
# How many bookmarks. $n: how many, a number.
ui-pdm-browse-views-n-bookmarks = { $n ->
    [one] { $n } bookmark
   *[other] { $n } bookmarks
}
# A search in one project. $n: how many items it found, a number.
ui-pdm-browse-views-n-items-found-in-the-project = { $n ->
    [one] { $n } item found in the project
   *[other] { $n } items found in the project
}
# in the bill of materials, its first column's heading: the row's number
ui-pdm-browse-views-no-column = No.
# A search in a bookmark and the bookmarks inside it. $n: how many items it found, a number.
ui-pdm-browse-views-n-items-found-here-and-inside = { $n ->
    [one] { $n } item found here and inside
   *[other] { $n } items found here and inside
}
