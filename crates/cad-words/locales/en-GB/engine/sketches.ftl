### Text of crates/cad-engine/src/sketches.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in sketch_of, passed to refuse
engine-sketches-name-is-not-a-sketch = { $name } is not a sketch
# in get, passed to refuse
engine-sketches-that-is-not-a-sketch = That is not a sketch
# in expression, passed to Invalid
engine-sketches-that-dimension-is-not-there = That dimension does not exist
# in expression, passed to Invalid
engine-sketches-only-a-dimension-takes-an-expression = Only a dimension accepts an expression
# in expression, passed to Invalid
engine-sketches-no-variable-is-called-n = No variable is called { $n }
# in move_point, passed to refuse
engine-sketches-finish-what-you-are-doing-first = Finish what you are doing first
# in solve_state, passed to Invalid
engine-sketches-sketch-solve-state-takes-external-geometry = sketch.solve_state accepts external geometry in the state only, not as links to the model
