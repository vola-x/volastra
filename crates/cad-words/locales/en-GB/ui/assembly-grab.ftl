### Text of crates/cad-ui/src/assembly_grab.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in label, passed to map_or_else
ui-assembly-grab-free = Free
# in movable, passed to ok_or
ui-assembly-grab-open-an-assembly-first = Open an assembly first
# in movable, passed to Err
ui-assembly-grab-select-the-components-to-move = Select the components to move
# in movable, passed to Some
ui-assembly-grab-name-s-part-is-missing = { $name }'s part is missing
# in movable, passed to Some
ui-assembly-grab-name-is-fixed-float-it-to = { $name } is fixed. Use Float before you move it.
# a component dragged, moved or turned that its mates leave no way to move
ui-assembly-grab-name-is-held-by-its-mates = { $name } cannot move because of its mates. Suppress or delete a mate to move it.
# in movable, passed to Some
ui-assembly-grab-name-is-a-patterns-copy-move = { $name } is a pattern's copy. Move the original component instead.
# in grab_accept, passed to Some
ui-assembly-grab-not-a-value = Not a valid value
# in grab_accept, passed to Err
ui-assembly-grab-fix-the-value-first = Fix the value first
# in move_together
ui-assembly-grab-rotate-component = Rotate Component
# in move_together
ui-assembly-grab-turning-the-components = Turning the components
# in move_together
ui-assembly-grab-turning-the-component = Turning the component
# in move_together
ui-assembly-grab-move-component = Move Component
# in move_together
ui-assembly-grab-moving-the-components = Moving the components
# in move_together
ui-assembly-grab-moving-the-component = Moving the component
