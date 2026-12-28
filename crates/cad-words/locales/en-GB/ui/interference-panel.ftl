### Text of crates/cad-ui/src/interference_panel.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in body, passed to group
ui-interference-panel-not-compared = Not compared
# in body, passed to group
ui-interference-panel-the-overlap-is-not-drawn = The overlap could not be drawn
# in body
ui-interference-panel-nothing-to-compare-there-are-fewer = There is nothing to compare. At least two components are needed.
# in body
ui-interference-panel-nothing-to-compare-there-are-fewer-2 = There is nothing to compare. At least two solid bodies are needed.
# in body
ui-interference-panel-no-interferences = No interferences
# in body, passed to near
ui-interference-panel-near-within-within = { $near } within { $within }
# in body, passed to near
ui-interference-panel-near-touching = { $near } touching
# in compared, passed to assembly
ui-interference-panel-every-component = Every component
# in compared, passed to else
ui-interference-panel-every-solid-body = Every solid body
# in compared, passed to assembly
ui-interference-panel-compared-with-every-other-component = Compared with every other component
# in compared, passed to else
ui-interference-panel-compared-with-every-other-solid-body = Compared with every other solid body
# in compared, passed to child
ui-interference-panel-also-those-within = Also those within
# in compared, passed to assembly
ui-interference-panel-components = Components
# in compared, passed to else
ui-interference-panel-bodies = Bodies
# in run_row, passed to table_button
ui-interference-panel-run-again = Run Again
# in run_row, passed to table_button
ui-interference-panel-compare-them-as-they-are-now = Compares them again as they are now
# in run_row, passed to pairs
ui-interference-panel-comparing = Comparing…
# in run_row, passed to pairs
ui-interference-panel-done-of-pairs = { $done } of { $pairs ->
    [one] { $pairs } pair
   *[other] { $pairs } pairs
}
# in run_row, passed to table_button
ui-interference-panel-stop = Stop
# in run_row, passed to table_button
ui-interference-panel-keep-what-is-found-so-far = Keeps the results found so far
# in run_row, passed to assembly
ui-interference-panel-the-assembly-has-changed-since = The assembly has changed since this was run
# in run_row, passed to assembly
ui-interference-panel-the-part-has-changed-since = The part has changed since this was run
# in run_row, passed to pairs
ui-interference-panel-stopped = Stopped
# in run_row, passed to pairs
ui-interference-panel-stopped-at-done-of-pairs = Stopped at { $done } of { $pairs ->
    [one] { $pairs } pair
   *[other] { $pairs } pairs
}

# The list's title: how many interferences found. $n: how many, a number.
ui-interference-panel-n-interferences = { $n ->
    [one] { $n } interference
   *[other] { $n } interferences
}
# The list's title while the comparing still runs. $n: how many, a number.
ui-interference-panel-n-interferences-so-far = { $n ->
    [one] { $n } interference so far
   *[other] { $n } interferences so far
}
# The title of the pairs that could not be compared. $n: how many, a number.
ui-interference-panel-n-pairs-not-compared = { $n ->
    [one] { $n } pair not compared
   *[other] { $n } pairs not compared
}
# The panel's foot in an assembly: what was compared. $components, $pairs:
# how many, numbers.
ui-interference-panel-components-pairs-compared = { $components ->
    [one] { $components } component
   *[other] { $components } components
}, { $pairs ->
    [one] { $pairs } close pair
   *[other] { $pairs } close pairs
} compared
# The panel's foot in a part: what was compared. $bodies, $pairs: how many,
# numbers.
ui-interference-panel-bodies-pairs-compared = { $bodies ->
    [one] { $bodies } solid body
   *[other] { $bodies } solid bodies
}, { $pairs ->
    [one] { $pairs } close pair
   *[other] { $pairs } close pairs
} compared
# After the foot's line: how long the comparing took. $secs: seconds, to a
# tenth.
ui-interference-panel-in-secs = {" "}in { $secs } s
# The foot: surface bodies left out. $n: how many, a number.
ui-interference-panel-surfaces-not-compared = { $n ->
    [one] { $n } surface body has no volume and was not compared
   *[other] { $n } surface bodies have no volume and were not compared
}
# The foot: parts whose files are missing. $n: how many, a number; $names:
# their names.
ui-interference-panel-parts-missing = { $n ->
    [one] { $n } part is missing and was not compared: { $names }
   *[other] { $n } parts are missing and were not compared: { $names }
}
