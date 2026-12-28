### Text of crates/cad-ui/src/pdm_browse.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in label, passed to self
ui-pdm-browse-kind = Kind
# in label, passed to self
ui-pdm-browse-state = State
# in label, passed to self
ui-pdm-browse-locked-by = Locked by
# in label, passed to self
ui-pdm-browse-project = Project
# in label, passed to self
ui-pdm-browse-bookmark = Bookmark
# in label, passed to self
ui-pdm-browse-changed = Changed
# in label, passed to self
ui-pdm-browse-created-by = Created by
# in kind_word, passed to k
ui-pdm-browse-part = Part
# in kind_word, passed to k
ui-pdm-browse-assembly = Assembly
# in kind_word, passed to k
ui-pdm-browse-drawing = Drawing
# in state_word, passed to s
ui-pdm-browse-draft = Draft
# in state_word, passed to s
ui-pdm-browse-in-review = In Review
# in state_word, passed to s
ui-pdm-browse-prototype = Prototype
# in state_word, passed to s
ui-pdm-browse-production = Production
# in state_word, passed to s
ui-pdm-browse-obsolete = Obsolete
# in locked_word, passed to l
ui-pdm-browse-me = Me
# in locked_word, passed to l
ui-pdm-browse-someone-else = Someone else
# in locked_word, passed to l
ui-pdm-browse-no-one = No one
# in changed_word, passed to c
ui-pdm-browse-last-24-hours = Last 24 hours
# in changed_word, passed to c
ui-pdm-browse-last-7-days = Last 7 days
# in changed_word, passed to c
ui-pdm-browse-earlier = Earlier
# in flip, passed to map_err
ui-pdm-browse-not-a-value-of-this-filter = { $value } is not a value for this filter
# in facet_values
ui-pdm-browse-someone = Someone
# in facet_summary
ui-pdm-browse-any = Any
# in search_name
ui-pdm-browse-everything = Everything
# in pdm_bookmark, passed to ok_or
ui-pdm-browse-pick-an-item-to-bookmark = Select an item to bookmark
# in pdm_bookmark, passed to Err
ui-pdm-browse-no-such-bookmark = That bookmark does not exist
# in pdm_bookmark, passed to Err
ui-pdm-browse-name-is-a-smart-bookmark-it = { $name } is a Smart Bookmark, so it finds its items by itself
# in pdm_bookmark, passed to unwrap_or_else
ui-pdm-browse-the-item = The item
# in pdm_bookmark, passed to on
ui-pdm-browse-bookmarked-title-in-name = Bookmarked { $title } in { $name }
# in pdm_bookmark, passed to else
ui-pdm-browse-took-title-out-of-name = Removed { $title } from { $name }
# in pdm_bookmark_call, passed to pdm_action_failed
ui-pdm-browse-bookmarks-not-changed = The bookmarks could not be changed
# in pdm_bookmark_call, passed to pdm_say_failed
ui-pdm-browse-bookmarks-not-changed-away = The bookmarks could not be changed: { $away }
# in pdm_bookmark_new, passed to ok_or
ui-pdm-browse-which-project-is-it-in = Choose the project it is in
# in pdm_bookmark_new, passed to Err
ui-pdm-browse-you-need-to-be-an-editor = You must be an editor in { $project } to create bookmarks in it
# in pdm_bookmark_new, passed to Err
ui-pdm-browse-a-bookmark-needs-a-name = Type a name for the bookmark
# in pdm_bookmark_rename, passed to ok_or
ui-pdm-browse-which-bookmark = No bookmark was given
# in pdm_bookmark_move, passed to Err
ui-pdm-browse-a-bookmark-cannot-go-inside-itself = A bookmark cannot be put inside itself
# in pdm_search, passed to ok_or
ui-pdm-browse-that-is-not-a-smart-bookmark = That is not a Smart Bookmark
# in pdm_search, passed to ok_or
ui-pdm-browse-which-filter = No filter was given
# in pdm_facet_value, passed to ok_or
ui-pdm-browse-which-value = No value was given
# in pdm_facet_value, passed to ok_or_else
ui-pdm-browse-no-project-called-s = There is no project called { $s }
# in pdm_facet_value, passed to ok_or_else
ui-pdm-browse-no-bookmark-called-s = There is no bookmark called { $s }
# in pdm_facet_value, passed to ok_or
ui-pdm-browse-not-signed-in = Not signed in
# in pdm_search_save, passed to say_status
ui-pdm-browse-saved-the-changes-to-name = Changes to { $name } saved
# in pdm_search_save, passed to ok_or
ui-pdm-browse-you-edit-no-project-to-keep = You are not an editor in any project
# in pdm_search_save, passed to Err
ui-pdm-browse-a-smart-bookmark-needs-a-name = Type a name for the Smart Bookmark
# in pdm_search_save, passed to say_status
ui-pdm-browse-saved-name-in-project-under-its = { $name } saved in { $project }. It is with the project's bookmarks on the left.
# in pdm_search_save, passed to pdm_action_failed
ui-pdm-browse-the-search-was-not-saved = The search was not saved
# in pdm_search_save, passed to pdm_say_failed
ui-pdm-browse-the-search-was-not-saved-away = The search was not saved: { $away }
# in pdm_bom_open, passed to ok_or
ui-pdm-browse-pick-an-assembly = Select an assembly
# in pdm_bom_open, passed to ok_or
ui-pdm-browse-that-item-is-not-loaded-yet = That item is still loading
# in pdm_bom_open, passed to Err
ui-pdm-browse-only-an-assembly-has-a-bill = Only an assembly has a bill of materials
# in pdm_bom_back, passed to Err
ui-pdm-browse-no-bill-of-materials-is-open = No bill of materials is open
# in pdm_browse_ui, passed to Err
ui-pdm-browse-which-line = No line was given
# in pdm_browse_menu, passed to submenu
ui-pdm-browse-nothing-to-pick-yet = There is nothing to select yet
# in pdm_browse_menu
ui-pdm-browse-as-it-opens-now = As It Would Open Now
# in pdm_browse_menu
ui-pdm-browse-as-committed = As Committed
# in pdm_browse_menu
ui-pdm-browse-as-released = As Released
# in bom_totals, passed to push_str
ui-pdm-browse-units-in-all = {" "}· { $units } in all
# in bom_totals, passed to push_str
ui-pdm-browse-some-parts-are-not-weighed = {" "}· the mass of some parts is not known
# in pdm_browse_menu, passed to entry
ui-pdm-browse-item-page = Item Page
# in pdm_browse_menu, passed to entry
ui-pdm-browse-bill-of-materials = Bill of Materials
# in pdm_browse_menu, passed to entry
ui-pdm-browse-remove-from-name = Remove from { $name }
# in pdm_browse_menu, passed to entry
ui-pdm-browse-new-bookmark-inside = New Bookmark Inside…
# in pdm_browse_menu, passed to entry
ui-pdm-browse-move-to-project-s-top = Move to { $project }’s Top
# in pdm_browse_menu, passed to entry
ui-pdm-browse-delete-bookmark = Delete Bookmark…
# A bill of materials counted: "3 parts · 7 pieces". $parts: how many different parts; $pieces: how many in all
ui-pdm-browse-parts-pieces = { $parts ->
    [one] { $parts } part
   *[other] { $parts } parts
} · { $pieces ->
    [one] { $pieces } piece
   *[other] { $pieces } pieces
}
# in pdm_browse_menu, passed to entry
ui-pdm-browse-open = Open
# in pdm_browse_menu, passed to entry
ui-pdm-browse-bookmark-2 = Bookmark…
# in pdm_browse_menu, passed to entry
ui-pdm-browse-rename = Rename…
