### Text of crates/cad-ui/src/palette.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in render
ui-palette-items-in-imbrex = Items in { -pdm }
# in render, passed to Some
ui-palette-opens-a-version-the-item = ↵ opens · ⌥↵ opens a version · ⌘↵ shows the item
# in render, passed to section
ui-palette-commands = Commands
# in render, passed to child
ui-palette-open-title-s-item-page = Open { $title }’s Item Page
# in render, passed to child
ui-palette-nothing-here-is-called-text = Nothing was found for “{ $text }”
# in render, passed to child
ui-palette-type-a-command = Type a command
# in search_all, passed to child
ui-palette-search-all-of-org-in-the = Search all of { $org } in the { -pdm } tab

# What the palette found, at its foot: commands alone. $commands: how many,
# a number.
ui-palette-n-commands = { $commands ->
    [one] { $commands } command
   *[other] { $commands } commands
}
# What the palette found, at its foot: items in the organisation's store,
# and commands (the first item's page is a command too). $items, $commands:
# how many, numbers.
ui-palette-n-items-n-commands = { $items ->
    [one] { $items } item
   *[other] { $items } items
} · { $commands ->
    [one] { $commands } command
   *[other] { $commands } commands
}
