### Text of crates/cad-ui/src/app_pane_sketches.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in fmt, passed to Result
ui-app-pane-sketches-name-of-sketch = { $name } of { $sketch }
# in pane_edit_dimension, passed to ok_or
ui-app-pane-sketches-which-dimension = No dimension was given
# in pane_edit_dimension, passed to ok_or
ui-app-pane-sketches-which-sketch = No sketch was given
# in pane_edit_dimension, passed to Err
ui-app-pane-sketches-open-a-part-first = Open a part first
# in pane_edit_dimension, passed to Err
ui-app-pane-sketches-edit-a-feature-that-uses-the = Edit a feature that uses the sketch first
# in pane_edit_dimension
ui-app-pane-sketches-a-reference-dimension-reads-the-geometry = A reference dimension only shows a measurement. Edit the sketch to change it.
# in pane_hint, passed to Some. $what: radius, diameter, angle or distance, the message's choice
ui-app-pane-sketches-type-the-what-applies-esc-cancels = Type the { $what ->
    [radius] radius
    [diameter] diameter
    [angle] angle
   *[distance] distance
} · ↵ applies · Esc cancels
# in go_to_sketch, passed to Err
ui-app-pane-sketches-that-sketch-is-gone = That sketch no longer exists
# in go_to_sketch, passed to Err
ui-app-pane-sketches-that-sketch-is-empty = That sketch is empty
