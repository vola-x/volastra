### Text of crates/cad-ui/src/free_views.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in stays
ui-free-views-variables-and-properties = variables and properties
# in sentence, passed to refused
ui-free-views-label-will-keep-no-history-every = { $label } will lose its history. Every feature is merged into its bodies as they are now. Undo brings the features back.
# in sentence, passed to else
ui-free-views-label-will-keep-no-history-every-2 = { $label } will lose its history. Every feature is merged into its bodies as they are now, and the curves of its sketches stay in the model. Undo brings the features back.
# in convert_question, passed to child
ui-free-views-convert-to-freeform = Convert to Freeform
# in convert_question, passed to child
ui-free-views-nothing-the-part-has-no-features = Nothing. The part has no features.
# in convert_question, passed to Some
ui-free-views-esc = Esc
# in convert_question, passed to button_waiting
ui-free-views-convert = Convert

# Convert to Freeform's question, its columns' headings: what goes and what
# stays.
ui-free-views-goes = Removed
ui-free-views-stays = Remains
# A row of what goes, after its count (drawn apart). $n: the count, a number.
ui-free-views-features = { $n ->
    [one] feature
   *[other] features
}
ui-free-views-sketches-that-do-not-show = { $n ->
    [one] hidden sketch
   *[other] hidden sketches
}
ui-free-views-relations-and-dimensions = { $n ->
    [one] relation or dimension
   *[other] relations and dimensions
}
ui-free-views-links-to-variables = { $n ->
    [one] link to a variable
   *[other] links to variables
}
# A row of what stays, after its count (drawn apart). $n: the count, a number.
ui-free-views-bodies-with-their-names = { $n ->
    [one] body, with its name, material and finish
   *[other] bodies, with their names, materials and finishes
}
ui-free-views-display-states = { $n ->
    [one] display state
   *[other] display states
}
ui-free-views-planes-where-they-are = { $n ->
    [one] plane, in its current position
   *[other] planes, in their current positions
}
ui-free-views-axes-where-they-are = { $n ->
    [one] axis, in its current position
   *[other] axes, in their current positions
}
ui-free-views-points-where-they-are = { $n ->
    [one] point, in its current position
   *[other] points, in their current positions
}
ui-free-views-projected-curves-that-show = { $n ->
    [one] visible Projected Curve, as curves
   *[other] visible Projected Curves, as curves
}
# A row of what stays: the shown sketches' curves, after their count.
# $curves, $sketches: how many, numbers.
ui-free-views-curves-of-shown-sketches = { $curves ->
    [one] curve
   *[other] curves
} of { $sketches ->
    [one] the visible sketch
   *[other] the { $sketches } visible sketches
}
# The question's line for sheet metal bodies. $n: how many, a number.
ui-free-views-sheet-metal-bodies-become = { $n ->
    [one] { $n } sheet metal body will become a plain solid.
   *[other] { $n } sheet metal bodies will become plain solids.
}
