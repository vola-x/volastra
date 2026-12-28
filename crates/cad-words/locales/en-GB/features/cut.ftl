### Text of crates/cad-features/src/cut.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in curve_tool, passed to new
features-cut-no-way = no direction
# in curve_tool, passed to new
features-cut-seen-end-on-the-line-cuts = The line is end-on to the view, so it cannot cut. Rotate the view and start Cut again.
# in tool_of, passed to Refusal
features-cut-that-sketch-has-no-curves-to = That sketch does not have any curves to cut with
# in tool_of, passed to element
features-cut-that-face = That face
# in tool_of, passed to refusal
features-cut-that-face-cannot-be-used = That face cannot be used
# in tool_of, passed to refusal
features-cut-cut-by-a-sketch-a-plane = Cut by a sketch, a plane, a face, a surface or a curve
# in failed_occt, passed to occt_failure
features-cut-the-geometry-would-not-build = the geometry could not be built
# in cutter, passed to failed_occt
features-cut-the-plane-it-cuts-by-cannot = The cutting plane could not be made
# in cutter, passed to failed_occt
features-cut-its-sketch-cannot-be-swept = The sketch could not be swept
# in sliced, passed to failed_occt
features-cut-the-cut-could-not-be-made = The cut could not be made
# in cut, passed to new
features-cut-nothing-to-cut = nothing to cut
# in cut, passed to new
features-cut-pick-two-or-more-bodies-to = Select two or more bodies to cut each other
# in cut, passed to new
features-cut-nothing-cuts = no cutting tool
# in cut, passed to new
features-cut-pick-what-cuts-a-sketch-a = Select what cuts: a sketch, a plane, a face, a surface or a curve
# in cut, passed to new
features-cut-it-cuts-itself = cuts itself
# in cut, passed to new
features-cut-tb-is-the-tool-it-does = { $tb } is the cutting tool, so it cannot be cut
# in cut, passed to new
features-cut-it-cuts-no-body = The cut does not reach a body
# in cut, passed to new
features-cut-the-bodies-it-cuts-have-no = The bodies to cut do not have a size
# in cut, passed to tool
features-cut-it-does-not-cut-named-a = The cut does not go through { $named }. A surface only cuts a body it crosses completely.
# in cut, passed to tool
features-cut-it-does-not-cut-named = The cut does not reach { $named }.
# in cut, passed to new
features-cut-they-do-not-cut-each-other = The selected bodies do not cut each other.
