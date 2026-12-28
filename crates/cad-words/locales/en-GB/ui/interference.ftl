### Text of crates/cad-ui/src/interference.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in value
ui-interference-not-compared = not compared
# in said
ui-interference-a-and-b-overlap-by-volume = { $a } and { $b } overlap by { $volume }
# in said
ui-interference-a-and-b-touch = { $a } and { $b } touch
# in said
ui-interference-a-and-b-are-show-apart = { $a } and { $b } are { $show } apart
# in said
ui-interference-a-and-b-compared = { $a } and { $b }: { $compared }
# in hint, passed to overlap
ui-interference-said-double-click-its-row-to = { $said } · Double-click its row to zoom to it
# in hint, passed to String
ui-interference-interference-analysis-click-a-row-to = Interference Analysis: select a row to see where it is · Select { $assembly ->
    [yes] components
   *[no] bodies
} to compare only those · Esc closes
# in interference_command, passed to Err
ui-interference-which-one = No item was given
# in interference_open, passed to ok_or
ui-interference-open-a-part-or-an-assembly = Open a part or an assembly first
# in interference_open, passed to Err
ui-interference-nothing-here-has-bodies-to-compare = There are no bodies here to compare
# in interference_select, passed to Err
ui-interference-which-two = Two components or bodies are needed
# in type_interference_near, passed to Err
ui-interference-a-distance-must-be-zero-or = The distance must be zero or more
# A pair's row in Interference, where the two touch and do not overlap
ui-interference-touching = touching
