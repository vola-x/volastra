### Text of crates/cad-kernel/src/mock_assembly.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in no_assembly, passed to verbatim
kernel-mock-assembly-the-document-is-not-an-assembly = the document is not an assembly
# in entity_of, passed to Err
kernel-mock-assembly-that-component-is-no-longer-in = That component is no longer in the assembly
# in entity_of, passed to Err
kernel-mock-assembly-label-is-missing = { $label } is missing
# in entity_of. $kind: face, edge, vertex or item, the message's choice
kernel-mock-assembly-the-kind-picked-on-display-name = The { $kind ->
    [face] face
    [edge] edge
    [vertex] vertex
   *[item] item
} selected on { $display_name } no longer exists
# in place_copies, passed to ok_or_else
kernel-mock-assembly-its-direction-reads-as-none = The direction could not be read
kernel-mock-assembly-an-assembly-cannot-go-inside-itself = An assembly cannot contain itself
# in part_link, passed to verbatim
kernel-mock-assembly-label-has-no-file-yet-save = Save { $label } first
# in part_link, passed to verbatim
kernel-mock-assembly-path-was-not-found = { $path } was not found
# in check_spec, passed to bad
kernel-mock-assembly-a-mate-is-between-two-components = Select the second entity on a different component
# in check_spec, passed to bad
kernel-mock-assembly-align-axes-takes-an-origin-on = Select two origins for Align Axes
# in assembly, passed to verbatim
kernel-mock-assembly-the-mocks-parts-have-one-body = In the test engine, each part has one body
# in assembly, passed to verbatim
kernel-mock-assembly-copy-takes-the-components-to-copy = copy needs the components to copy
# in assembly, passed to verbatim
kernel-mock-assembly-copy-takes-one-placement-for-each = copy needs one placement for each component, or none
# in assembly, passed to verbatim
kernel-mock-assembly-pick-the-components-to-copy = Select the components to copy
# in assembly, passed to verbatim
kernel-mock-assembly-a-patterns-copy-is-placed-by = That is a pattern's copy. Select the original component.
# in assembly, passed to verbatim
kernel-mock-assembly-a-pattern-makes-2-instances-or = A pattern needs at least 2 instances
# in assembly, passed to verbatim
kernel-mock-assembly-skip-fewer-instances-every-copy-is = At least one copy must remain. Skip fewer instances.
# in assembly, passed to verbatim
kernel-mock-assembly-a-pattern-can-make-at-most = A pattern can make at most 1000 components. Lower the count or copy fewer components.
# in assembly, passed to circular
kernel-mock-assembly-pick-an-axis-a-straight-edge = Select an axis, a straight edge, or a round face or edge to turn about
# in assembly, passed to else
kernel-mock-assembly-pick-a-straight-edge-a-flat = Select a straight edge, a flat face, a round face or edge, or an axis for its direction
# in assembly, passed to verbatim
kernel-mock-assembly-pick-its-second-direction = Select a straight edge, a flat face, a round face or edge, or an axis for Direction 2
# as the engine's
kernel-mock-assembly-that-pattern-is-no-longer-in = That pattern is no longer in the assembly
# in assembly, passed to verbatim
kernel-mock-assembly-replace-takes-the-components-to-point = replace needs the components to replace
# in assembly, passed to verbatim
kernel-mock-assembly-a-pattern-places-display-name-change = { $display_name } is positioned by a pattern. Change the pattern or its original component.
# in variables, passed to verbatim
kernel-mock-assembly-name-is-used-by-join-change = { $name } is used by { $join }. Change those first.
kernel-mock-assembly-the-mock-makes-no-sub-assemblies = The test engine cannot make sub-assemblies or virtual parts
