### Text of crates/cad-engine/src/calls.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in needed, passed to refuse
engine-calls-it-needs-its-id-type-one = Type a value for { $id }
# in current, passed to refuse: a tool's call an agent or a script wrote, with an input
# the tool does not have. $id is it, $ids those it has, by the ids a call uses.
engine-calls-tool-has-no-input = { $count ->
    [0] { $tool } does not have an input called { $id }. This tool does not have any inputs.
   *[other] { $tool } does not have an input called { $id }. Use one of these: { $ids }.
}
# in current, passed to refuse: as above, for a number
engine-calls-tool-has-no-number = { $count ->
    [0] { $tool } does not have a number called { $id }. This tool does not have any numbers.
   *[other] { $tool } does not have a number called { $id }. Use one of these: { $ids }.
}
# in current, passed to refuse: as above, for an option
engine-calls-tool-has-no-option = { $count ->
    [0] { $tool } does not have an option called { $id }. This tool does not have any options.
   *[other] { $tool } does not have an option called { $id }. Use one of these: { $ids }.
}
# in current, passed to refuse: an option the tool has, at a value it cannot take
engine-calls-tool-option-takes = { $tool }’s { $id } cannot be { $value }. Use one of { $ids }.
# in knit, passed to refuse
engine-calls-pick-the-surfaces-to-knit = Select the surfaces to knit
# in delete_body, passed to refuse
engine-calls-there-are-no-bodies-to-delete = There are no bodies to delete
# in delete_body, passed to refuse
engine-calls-pick-the-bodies-to-delete = Select the bodies to delete
# in shell, passed to refuse
engine-calls-there-is-no-solid-to-shell = There is no solid to shell
# in shell, passed to faces_picked
engine-calls-to-open = to open
# in shell, passed to face_ref: a Shell's faces kept solid
engine-calls-to-keep-solid = to keep solid
# in shell, passed to face_ref: the faces a Shell's walls follow
engine-calls-for-the-walls-to-follow = for the walls to follow
# in shell, passed to refuse: a face kept solid or followed on another body
engine-calls-pick-faces-of-the-body-it-opens = Select faces of the body to shell
# in draft, passed to refuse
engine-calls-there-is-no-solid-to-draft = There is no solid to draft
# in draft, passed to faces_picked
engine-calls-to-draft = to draft
# in draft, passed to refuse
engine-calls-pick-the-neutral-plane = Select the neutral plane
# in draft, passed to face_ref
engine-calls-for-the-neutral-plane = for the neutral plane
# in combine, passed to refuse
engine-calls-there-are-no-bodies-to-combine = There are no bodies to combine
# in combine, passed to refuse
engine-calls-pick-the-main-body = Select the main body
# in mirror, passed to refuse
engine-calls-there-is-nothing-to-mirror = There is nothing to mirror
# in mirror, passed to refuse
engine-calls-pick-the-plane-to-mirror-about = Select the plane to mirror about
# in linear_pattern, passed to refuse
engine-calls-there-is-nothing-to-copy = There is nothing to copy
# in linear_pattern, passed to direction
engine-calls-pick-the-direction = Select the direction
# in linear_pattern, passed to direction
engine-calls-pick-direction-2 = Select Direction 2
# in circular_pattern, passed to refuse
engine-calls-pick-the-axis = Select the axis
# in move_bodies, passed to refuse
engine-calls-there-are-no-bodies-to-move = There are no bodies to move
# in move_bodies, passed to face_targets
engine-calls-the-faces-and-edges-to-move = the faces and edges to move
# in move_bodies, passed to refuse
engine-calls-pick-the-bodies-to-move-or = Select the bodies to move or copy
# in move_bodies, passed to pick
engine-calls-pick-what-it-moves-along-an = Select an edge, an axis or a plane to move along
# in move_bodies, passed to pick
engine-calls-pick-the-point-it-moves-from = Select the point to move from
# in move_bodies, passed to pick
engine-calls-pick-the-point-it-moves-to = Select the point to move to
# in face_targets, passed to refuse
engine-calls-pick-faces-and-edges-of-one = Select faces and edges of one body
# in face_targets, passed to refuse
engine-calls-pick-what = Select { $what }
# in scale, passed to refuse
engine-calls-there-are-no-bodies-to-scale = There are no bodies to scale
# in scale, passed to face_targets
engine-calls-the-faces-and-edges-to-scale = the faces and edges to scale
# in scale, passed to refuse
engine-calls-pick-the-bodies-to-scale = Select the bodies to scale
# in scale, passed to refuse
engine-calls-pick-the-point-it-scales-about = Select the point to scale about
# in extrude, passed to refuse
engine-calls-pick-the-profile-to-extrude = Select the profile to extrude
# in extrude, passed to refuse
engine-calls-pick-the-plane-it-starts-on = Select the plane to start on
# in extrude_end, passed to picked
engine-calls-pick-the-vertex-it-ends-at = Select the vertex to end at
# in extrude_end, passed to picked
engine-calls-pick-the-face-it-ends-at = Select the face to end at
# in extrude_end, passed to picked
engine-calls-pick-the-body-it-ends-at = Select the body to end at
# in revolve, passed to refuse
engine-calls-pick-the-profile-to-turn = Select the profile to revolve
# in revolve, passed to refuse
engine-calls-pick-the-axis-to-turn-about = Select the axis to turn about
# in sweep, passed to refuse
engine-calls-pick-the-profile-to-sweep = Select the profile to sweep
# in hole, passed to refuse
engine-calls-no-solid-body-is-under-the = No solid body is under the holes
# in hole, passed to refuse
engine-calls-size-is-not-an-iso-metric = { $size } is not an ISO metric size
# in hole, passed to refuse
engine-calls-click-on-the-face-where-each = Click a face to place each hole
# in hole, passed to refuse
engine-calls-pick-the-face-the-holes-go = Select the face for the holes
# in hole, passed to face_ref
engine-calls-the-holes-go-on = the holes go on
# in hole, passed to refuse
engine-calls-holes-go-on-a-flat-face = Select a flat face for the holes
# in fillet, passed to chamfer
engine-calls-there-is-no-solid-to-chamfer = There is no solid to chamfer
# in fillet, passed to else
engine-calls-there-is-no-solid-to-round = There is no solid to round
# in fillet, passed to chamfer
engine-calls-it-chamfers-no-edges-pick-some = Select edges to chamfer
# in fillet, passed to else
engine-calls-it-rounds-no-edges-pick-some = Select edges to round
# in fillet, passed to refuse
engine-calls-the-part-has-nothing-built-yet = The part has nothing built yet
# in paths, passed to refuse
engine-calls-its-param-cannot-follow-a-variable = { $param } cannot use a variable. Type a number.
