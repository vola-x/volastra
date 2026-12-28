### Text of crates/cad-ui/src/pdm_inspector.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in nothing_picked
ui-pdm-inspector-bookmark-item-in-none-of-them = { $bookmark ->
    [one] { $bookmark } bookmark
   *[other] { $bookmark } bookmarks
} · { $item ->
    [one] { $item } item
   *[other] { $item } items
} without a bookmark
# in nothing_picked
ui-pdm-inspector-bookmark = Bookmark
# in nothing_picked, passed to map_or_else
ui-pdm-inspector-search = Search
# in nothing_picked
ui-pdm-inspector-locked-by-me = Locked by me
# in nothing_picked
ui-pdm-inspector-recent = Recent
# in nothing_picked, passed to child
ui-pdm-inspector-pick-an-item-to-see-it = Select an item to see its details. Double-click to open it, or drag it onto a bookmark to add it there.
# in tabbed, passed to new
ui-pdm-inspector-overview = Overview
# in tabbed, passed to new
ui-pdm-inspector-versions-n-versions = Versions · { $n_versions }
# in tabbed, passed to new
ui-pdm-inspector-used-in-n-used = Used In · { $n_used }
# in tabbed, passed to new
ui-pdm-inspector-properties = Properties
# in head
ui-pdm-inspector-v-number-waits-in-review-to = v{ $number } has been waiting for review since { $now }, to become { $revision } ({ $level })
# in head
ui-pdm-inspector-locked-by-you-since-now = Locked by you since { $now }
# in head
ui-pdm-inspector-locked-by-name-since-now = Locked by { $name } since { $now }
# in head
ui-pdm-inspector-not-locked = Not locked
# in head
ui-pdm-inspector-opening = Opening…
# in head
ui-pdm-inspector-opened = Opened
# in head
ui-pdm-inspector-open = Open
# in head, passed to btn
ui-pdm-inspector-item-page = Item Page
# in kind_word, passed to k
ui-pdm-inspector-part = Part
# in kind_word, passed to k
ui-pdm-inspector-assembly = Assembly
# in kind_word, passed to k
ui-pdm-inspector-drawing = Drawing
# in versions_section, passed to new
ui-pdm-inspector-all = All
# in versions_section, passed to new
ui-pdm-inspector-revisions = Revisions
# in versions_section, passed to new
ui-pdm-inspector-releases = Releases
# in versions_section, passed to heading
ui-pdm-inspector-versions-n = Versions · { $n }
# in details_sections, passed to work
ui-pdm-inspector-properties-v-number = Properties · v{ $number }
# in used_sections, passed to heading
ui-pdm-inspector-where-used-n = Where used · { $n }
# in used_sections, passed to map_or_else
ui-pdm-inspector-an-item = An item
# in used_sections, passed to btn
ui-pdm-inspector-close-bill-of-materials = Close Bill of Materials
# in used_sections, passed to btn
ui-pdm-inspector-bill-of-materials = Bill of Materials
# in used_sections, passed to heading
ui-pdm-inspector-contains-count = Contains · { $count }
# in facts, passed to level
ui-pdm-inspector-production = Production
# in facts, passed to level
ui-pdm-inspector-prototype = Prototype
# in facts, passed to fact
ui-pdm-inspector-state = State
# in facts, passed to fact
ui-pdm-inspector-released = Released
# in facts, passed to fact
ui-pdm-inspector-project = Project
# in facts, passed to fact
ui-pdm-inspector-on-this-computer = On this computer
# in facts, passed to text
ui-pdm-inspector-not-yet-opening-fetches-it = No. It is downloaded when you open it.
# in loading
ui-pdm-inspector-loading = Loading…

# Under a bookmark's or a search's name: how many items it lists. $n: how
# many, a number.
ui-pdm-inspector-n-items = { $n ->
    [one] { $n } item
   *[other] { $n } items
}
# Contains: an item every use of which is suppressed in the assembly, in the place of "×4"
ui-pdm-inspector-suppressed = suppressed
