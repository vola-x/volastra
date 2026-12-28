# The app's own sentences that belong to no one area: commands refused, stubs.
# Each message's comment says where it shows.

# A stub shown greyed in a bar or panel, in its tooltip; a command or choice
# refused because it is not built (command_bar::NOT_BUILT).
app-not-built-yet = Not supported yet

# A command asked for where it does not apply (its When), or that would do
# nothing there (app_state, app_make_way). $title: the command's title.
app-not-available = { $title } is not available right now

# A command registered with nothing to run it (app_state's last arm).
# $title: the command's title.
app-command-not-built = { $title } is not available yet

# Nothing: where a text is optional and a message is wanted (a tool's prompt
# not given). Every language leaves it empty.
app-empty = {""}

# OK, as on every tool's and dialog's button and keys card: one word for all
app-ok = OK

# Cancel, as on every tool's and dialog's button and keys card: one word for all
app-cancel = Cancel

# A count of components, as a panel's title or a sentence's piece says it
# ("1 component", "3 components"). $n: how many, a number.
app-n-components = { $n ->
    [one] { $n } component
   *[other] { $n } components
}

# A count of bodies ("1 body", "3 bodies"). $n: how many, a number.
app-n-bodies = { $n ->
    [one] { $n } body
   *[other] { $n } bodies
}


# A count of parts ("1 part", "3 parts"). $n: how many, a number.
app-n-parts = { $n ->
    [one] { $n } part
   *[other] { $n } parts
}

# A count of references picked ("1 reference", "3 references"). $n: how
# many, a number.
app-n-references = { $n ->
    [one] { $n } reference
   *[other] { $n } references
}
# Between the names of a list but the last two: "Plate, Pin and Bolt"
app-list-separator = {", "}
# A name added to a list of names: "Plate, Pin". $first: the names before it; $next: the name. A list drawn where it is shown (the engine's sentences): app-list-and ends it
app-list-next = { $first }{ app-list-separator }{ $next }
# The end of a list of names: "Plate, Pin and Bolt". $first: the names before the last, with list-separator between them; $last: the last name
app-list-and = { $first } and { $last }
# The end of a list of names given as a choice: "Plate, Pin or Bolt". $first: the names before the last, with list-separator between them; $last: the last name
app-list-or = { $first } or { $last }
# A list of names cut short: "Plate, Pin, Bolt and 2 more". $names: the first three, with list-separator between them; $more: how many more
app-names-and-more = { $names } and { $more } more
# A reason written without a full stop (a button's tooltip) said as a
# sentence where it is read on its own: an Imbrex dialog's error line.
# $text: the reason.
app-sentence = { $text }.
# What failed and why, where the two come apart: "Reading the store: the disk
# is full" (Imbrex's file errors). $what: what was being done; $why: why it
# failed.
app-what-and-why = { $what }: { $why }
# Two sentences said one after the other: what a dialog lists of what happened
# (Disconnect's notes). $first, $second: the sentences, each with its full stop.
app-sentences = { $first } { $second }
# Two reasons side by side: why each of several components stays where it is
# (Move). $first, $second: the reasons, the first maybe itself two.
app-clauses = { $first } · { $second }
# Two reasons in a row, each said once: what broke a part's features, what
# a drawing could not find. $first, $second: the reasons, the first maybe
# itself several.
app-reasons = { $first }; { $second }
# Between the parts of a compact line, each a fact of its own: "3 bodies · 2 sketches"
app-clause-separator = {" · "}
# Between reasons or problems in a row: "No such variable; a number is needed"
app-reason-separator = {"; "}
# A label and its value, a summary or what it names: "State: Draft", "Spacing: 20 mm". $label: the label; $value: what it says
app-label-value = { $label }: { $value }
# Words and the key that runs them, in a tooltip: "Copies across too (D)". $text: the words; $key: the key as the keymap names it
app-with-key = { $text } ({ $key })
# Words with an aside in brackets: a unit after a column's title, a set's label after its part number, the axis a view looks along. $text: the words; $aside: the aside
app-with-aside = { $text } ({ $aside })
# A hint's clause naming the key that does something: "S sketches on it", "Esc cancels". $key: the key as the keymap names it; $does: what it does, a verb first
app-key-does = { $key } { $does }
# A name and what shows of it, as a tab or a window's title says it: "Part1 — Flow". $name: the document's name; $what: what shows of it
app-name-and-what = { $name } — { $what }
