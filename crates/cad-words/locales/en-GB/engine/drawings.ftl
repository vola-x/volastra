### Text of crates/cad-engine/src/drawings.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in not_held, passed to map_or_else
engine-drawings-that-part = That part
# in not_held, passed to fail
engine-drawings-what-has-not-reached-the-drawing = { $what } is still loading into the drawing
# in holder, passed to refuse
engine-drawings-an-assembly-holds-its-parts-as = An assembly contains its parts as components
# in part_closed, passed to refuse
engine-drawings-drawings-of-assemblies-take-the-assembly = Open the assembly in a tab to draw it
# in held_subject, passed to fail
engine-drawings-label-has-nothing-to-draw = { $label } has nothing to draw
# in frame_of, passed to refuse
engine-drawings-a-view-frame-needs-two-perpendicular = a view frame needs two perpendicular directions
# in planes_of, passed to refuse
engine-drawings-a-section-parent-needs-a-normal = a section parent needs a normal
# in planes_of, passed to refuse
engine-drawings-a-section-needs-a-normal = a section needs a normal
# in flat_body, passed to fail
engine-drawings-label-has-no-body-body-now = { $label } no longer has a body named { $body }. Choose another body for this view.
# in flat_body, passed to refuse
engine-drawings-no-flat-of-label-came-with = { $part } does not contain a flat pattern of { $body }. Open the part to create it.
# in flat_body, passed to refuse
engine-drawings-an-assembly-lays-nothing-flat-draw = An assembly does not have a flat pattern. Draw the part instead.
# in flat_body, passed to refuse
engine-drawings-b-is-not-sheet-metal-so = { $body } is not sheet metal, so it does not have a flat pattern
# in flat_body, passed to refuse
engine-drawings-it-does-not-lie-flat-why = The body could not be flattened: { $why }
# in flat_reference_add, passed to fail
engine-drawings-the-part-has-no-body-body = The part no longer has a body named { $body }. Choose another body for this view.
# in flat_reference_add, passed to refuse
engine-drawings-nothing-of-the-folded-part-is = That line could not be matched to the folded part. Open the part and select it again.
# in flat_reference_add, passed to refuse
engine-drawings-el-is-not-on-the-flat = { $element } no longer exists on the flat pattern. Select it again.
# in flat_reference_add, passed to refuse
engine-drawings-that-element-has-no-lasting-id = That element cannot be referenced
# in projected, passed to fail
engine-drawings-the-view-could-not-be-projected = The view could not be projected: { $error }
# in not_on_assembly, passed to refuse
engine-drawings-dimensions-do-not-attach-to-an = Dimensions cannot be added to an assembly's lines yet
# in reference_add, passed to refuse
engine-drawings-el-is-not-on-the-part = { $element } no longer exists on the part. Select it again.
# in reference_rebind, passed to refuse
engine-drawings-an-id-names-one-element-re = Each id belongs to one element. Re-attaching adds a new reference.
# in reference_rebind, passed to refuse
engine-drawings-that-reference-is-gone-attach-it = That reference no longer exists. Attach it again.
