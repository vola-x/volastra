### Text of crates/cad-sketch/src/template.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in extract, passed to Err
sketch-template-pick-the-curves-the-template-holds = Select the curves for the template
# in extract, passed to Err
sketch-template-name-goes-into-a-template-only = { $name } must be exploded first. Use Explode Entities, or leave it out.
# in extract, passed to ok_or
sketch-template-pick-the-point-the-template-is = Select the template's insertion point
# in place, passed to ok_or_else
sketch-template-name-holds-no-curves = { $name } does not contain any curves
# in solved, passed to Err
sketch-template-name-cannot-be-drawn-with-these = { $name } cannot be drawn with these values. Change the last value back.
