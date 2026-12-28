### Text of crates/cad-engine/src/assembly.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

engine-assembly-an-assembly-cannot-go-inside-itself = An assembly cannot contain itself
# in no_assembly, passed to refuse
engine-assembly-the-document-is-not-an-assembly = the document is not an assembly
# in gone, passed to RpcError
engine-assembly-that-component-is-no-longer-in = That component is no longer in the assembly
# in tree, passed to Some
engine-assembly-no-direction = no direction
# in entity_of, passed to Err
engine-assembly-label-is-missing = { $label } is missing
# in entity_of
engine-assembly-the-as-str-picked-on-display = The selected { $kind } on { $component } no longer exists
# in entity_of, passed to Err
engine-assembly-the-as-str-picked-is-on = The selected { $kind } is on { $body }, which is not part of { $component }
# in live, passed to Err
engine-assembly-a-component-it-mates-is-gone = a mated component was deleted
# in live, passed to Err
engine-assembly-what-it-mates-is-gone = the mated geometry no longer exists
# in pattern_frame, passed to circular
engine-assembly-its-axis-must-be-an-axis = The axis must be an axis, a straight edge, or a round face or edge
# in pattern_frame, passed to else
engine-assembly-its-direction-must-be-a-straight = The direction must be a straight edge, a flat face, a round face or edge, or an axis
# Make Flexible, on a sub-assembly nothing in which is left free to move
engine-assembly-nothing-inside-name-can-move = Unable to make { $name } flexible. Nothing inside it can move.
# in not_a_copy, passed to refuse
engine-assembly-by-places-label-instance-change-by = { $label }<{ $instance }> is positioned by { $by }. Change { $by } or its original component instead.
# in pattern, passed to refuse
engine-assembly-that-pattern-is-no-longer-in = That pattern is no longer in the assembly
# in pattern, passed to refuse
engine-assembly-pick-the-components-to-copy = Select the components to copy
# in pattern, passed to refuse
engine-assembly-its-spacing-must-be-more-than = The spacing must be more than 0
# in pattern, passed to refuse
engine-assembly-its-angle-must-be-more-than = The angle must be more than 0
# in pattern, passed to refuse
engine-assembly-a-pattern-makes-2-instances-or = A pattern needs at least 2 instances
# in pattern, passed to refuse
engine-assembly-skip-fewer-instances-every-copy-is = At least one copy must remain. Skip fewer instances.
# in pattern, passed to refuse
engine-assembly-a-pattern-can-make-at-most = A pattern can make at most { $most } components. Lower the count or copy fewer components.
# in pattern, passed to refuse
engine-assembly-its-direction-cannot-be-on-one = The pattern's direction cannot come from one of its own copies
# in pattern, passed to circular
engine-assembly-pick-an-axis-a-straight-edge = Select an axis, a straight edge, or a round face or edge to turn about
# in pattern, passed to else
engine-assembly-pick-a-straight-edge-a-flat = Select a straight edge, a flat face, a round face or edge, or an axis for its direction
# in pattern, passed to refuse: a linear component pattern's Direction 2 has nothing selected, or what gives no direction
engine-assembly-pick-its-second-direction = Select a straight edge, a flat face, a round face or edge, or an axis for Direction 2
# in pattern and in the pattern's row: its two directions are parallel, so its rows would lie on one line
engine-assembly-its-directions-must-cross = Direction 2 must not be parallel to Direction 1
# in not_there, passed to RpcError
engine-assembly-name-is-not-there-any-more = { $name } no longer exists
# in take, passed to refuse
engine-assembly-label-has-no-file-yet-save = Save { $label } first
# in script_of, passed to refuse
engine-assembly-label-has-no-file = { $label } was never saved to a file
# in set_arguments, passed to refuse
engine-assembly-which-components = No components were given
# in set_arguments, passed to refuse
engine-assembly-select-uses-of-one-algorithmic-part = Select uses of one algorithmic part
# in set_arguments, passed to refuse
engine-assembly-label-has-no-arguments = { $label } does not have any arguments
# in set_arguments, passed to refuse
engine-assembly-label-has-no-argument-name = { $label } does not have an argument called { $name }
# in set_arguments, passed to refuse
engine-assembly-name-is-not-a-number-so = { $name } is not a number, so it cannot use a variable
# in clash_anywhere, passed to config
engine-assembly-in-configuration-name-who-why = In configuration { $name }, { $who }: { $why }
# in clash_anywhere: a use refused by name
engine-assembly-who-why = { $who }: { $why }
# in insert, passed to refuse
engine-assembly-a-surface-body-cannot-be-a = A surface body cannot be a part
# in insert, passed to refuse
engine-assembly-label-has-no-such-body = That body does not exist in { $label }
# in to_split, passed to refuse
engine-assembly-it-is-one-body-already = This part has only one body
# in to_split, passed to refuse
engine-assembly-a-patterns-seed-or-copy-is = Unable to split a component in a pattern. Delete the pattern first.
# in to_split, passed to refuse
engine-assembly-a-sub-assembly-is-not-split = Unable to split a sub-assembly. Open it to change it.
# in split, passed to refuse
engine-assembly-at-least-one-body-is-kept = Keep at least one body
# in copy, passed to refuse
engine-assembly-copy-takes-the-components-to-copy = copy needs the components to copy
# in copy, passed to refuse
engine-assembly-copy-takes-one-placement-for-each = copy needs one placement for each component, or none
# in reorder_mates, passed to RpcError
engine-assembly-that-mate-is-no-longer-in = That mate is no longer in the assembly
# in replace, passed to refuse
engine-assembly-replace-takes-the-components-to-point = replace needs the components to replace
# in asked, passed to refuse
engine-assembly-tool-is-not-a-mates-call = { $tool } is not a mate's call
# in asked, passed to refuse
engine-assembly-pick-two-entities-to-mate = Select two entities to mate
# in check, passed to refuse
engine-assembly-a-mate-is-between-two-components = Select the second entity on a different component
# in check, passed to refuse
engine-assembly-the-assembly-mates-by-its-planes = Select one of the assembly's planes, axes or its origin
# in check, passed to refuse
engine-assembly-align-axes-takes-an-origin-on = Select two origins for Align Axes
# in check, passed to refuse: a Distance or an Angle with limits, set to a value past them
engine-assembly-the-value-is-outside-its-limits = The value must be within the limits of the mate
# in put_at, passed to refuse: a Distance or an Angle with limits, set to a value within them
engine-assembly-the-other-mates-prevent-this-value = Unable to move the component to this value because other mates prevent it
# in component_suppress, passed to refuse
engine-assembly-select-the-components-to-suppress = Select the components to suppress
# in result_of, passed to fail
engine-assembly-a-mate-has-no-shape = A mate does not have any geometry
# in placed_element, passed to refuse
engine-assembly-pick-a-face-an-edge-or = Select a face, an edge or a vertex of a component
# in placed_element, passed to refuse
engine-assembly-id-s-part-is-not-loaded = { $id }'s part is not loaded
# in placed_element, passed to refuse
engine-assembly-pick-a-face-an-edge-or-2 = Select a face, an edge or a vertex
# in placed_element, passed to refuse
engine-assembly-that-is-not-on-the-part = That geometry no longer exists. Select it again.
# in placed_element, passed to RpcError
engine-assembly-the-distance-could-not-be-measured = The distance could not be measured
# in kind_word: the kind of element a sentence names ("The { $kind } picked …")
engine-assembly-face = face
# in kind_word
engine-assembly-edge = edge
# in kind_word
engine-assembly-vertex = vertex
# in kind_word: an element of another kind
engine-assembly-item = item

# A mate that lost what it is between: its status's summary, in the tree and on its card
engine-assembly-broken = broken
# in own_parts_asked, passed to refuse: a body asked to go into an assembly as a part of its own that is only a piece of its part; $body and $part are their names
engine-assembly-body-is-a-piece-of-part = { $body } is not its own part. Open { $part } and choose Role › Its Own Part for it first.

## Parts and sub-assemblies an assembly keeps in its own file (assembly/own.rs)

# New Part in the assembly, and Rename, with nothing typed
engine-assembly-give-the-part-a-name = Type a name
engine-assembly-it-is-not-kept-in-this = This is not a virtual part of this assembly
engine-assembly-it-is-kept-in-this-assembly = This is already a virtual part of this assembly
engine-assembly-that-is-the-assemblys-own-file = That is the assembly's own file. Choose another name.
engine-assembly-an-algorithmic-part-keeps-its-file = An algorithmic part cannot be virtual. Its script needs its own file.
# Insert Components: $label the part's name
engine-assembly-it-is-inside-another-assembly = { $label } is a virtual part of another assembly. Use Save to Its Own File… there first
