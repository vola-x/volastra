### Text of crates/cad-core/src/document.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in through_label
core-document-origin = Origin
# in move_run_to, passed to Refused
core-document-only-a-features-own-row-moves = Only features can be moved
# in move_run_to, passed to Refused
core-document-label-is-below-the-rollback-bar = { $label } is below the rollback bar. Use Roll to End before you move it.
# in move_run_to, passed to single
core-document-label-cannot-go-below-the-rollback = { $label } cannot be moved below the rollback bar
# in move_run_to, passed to else
core-document-a-folder-cannot-go-below-the = A folder cannot be moved below the rollback bar
# in move_run_to, passed to Refused
core-document-label-uses-label2-so-it-cannot = { $label } uses { $label2 }, so it cannot be moved above it
# in move_run_to, passed to Refused
core-document-label-uses-label2-so-label2-cannot = { $label } uses { $label2 }, so { $label2 } cannot be moved below it
# DEFAULT_NOT_DISPLAY: why the default configuration cannot be made display only
core-document-the-default-configuration-cannot-be-display = The default configuration cannot be display only. Make another configuration the default first.
# The three standard planes every part and assembly starts with, as the tree,
# the view and a tool's boxes name them. Only shown: their ids say which is
# which, and a file keeps their English
core-document-front-plane = Front Plane
core-document-top-plane = Top Plane
core-document-right-plane = Right Plane
# One of the origin's three axes, as the tree and a tool's boxes name it
# $axis: X, Y or Z
core-document-axis-of-the-origin = { $axis } Axis
