### Text of crates/cad-ui/src/app_datum_rows.rs: a plane, an axis or a point selected
### from the tree while a sketch is open. Each message's comment names the
### function it is in and what it is passed to.

# in pick_datum_row, passed to say: a plane, an axis or a point made after the open sketch
ui-app-datum-rows-label-is-made-after-this-sketch = { $label } comes after this sketch in the tree, so the sketch cannot use it
# in pick_datum_row, passed to say: a plane selected whose plane is parallel to the open sketch's
ui-app-datum-rows-that-plane-is-parallel-to = That plane is parallel to the sketch, so it does not cross it
