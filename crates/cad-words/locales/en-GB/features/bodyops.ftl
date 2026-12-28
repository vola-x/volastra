### Text of crates/cad-features/src/bodyops.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in delete_body, passed to new
features-bodyops-no-bodies = no bodies
# in delete_body, passed to new
features-bodyops-pick-the-bodies-to-delete = Select the bodies to delete
# in delete_body, passed to new
features-bodyops-a-body-it-deletes-is-gone = a body it deletes no longer exists
# in delete_body
features-bodyops-a-body-it-deletes-is-gone-2 = A body it deletes no longer exists
# in delete_body, passed to else
features-bodyops-gone-bodies-it-deletes-are-gone = { $gone } of the bodies to delete no longer exist
# in pivot_of, passed to occt_failure
features-bodyops-does-not-build = could not be built
# in pivot_of, passed to occt_failure
features-bodyops-its-pivot-could-not-be-found = The pivot could not be found
# in pivot_among, passed to new
features-bodyops-no-pivot = no size
# in pivot_among, passed to new
features-bodyops-its-bodies-have-no-shape-to = The bodies do not have a size, so the pivot could not be placed
# in line_between, passed to new
features-bodyops-no-line = one point, not two
# in line_between, passed to new
features-bodyops-the-lines-two-points-are-one = The two points are in the same place. Click two different points.
# in motion_of, passed to new
features-bodyops-not-a-number = not a number
# in motion_of, passed to new
features-bodyops-its-what-is-not-a-number = The { $what ->
    [distance] distance
    [move] move
   *[angle] angle
} is not a number. Check the variables it uses.
# in motion_of, passed to new
features-bodyops-no-move = no distance or angle
# in motion_of, passed to new
features-bodyops-type-how-far-along-it-moves = Type the distance to move
# in motion_of, passed to new
features-bodyops-the-two-points-are-one-pick = The two points are in the same place. Select a different point to move to.
# in motion_of, passed to new
features-bodyops-type-the-angle-it-turns = Type the angle to rotate
# in motion_of, passed to new
features-bodyops-type-how-far-it-moves-x = Type how far to move: ΔX, ΔY or ΔZ
# in move_bodies, passed to new
features-bodyops-no-copy = no copy
# in move_bodies, passed to new
features-bodyops-copy-takes-whole-bodies-faces-and = Select whole bodies to copy
# in move_bodies, passed to new
features-bodyops-pick-the-bodies-to-move-or = Select the bodies to move or copy
# in move_bodies, passed to new
features-bodyops-too-many = too many
# in move_bodies, passed to new
features-bodyops-it-makes-most-copies-at-most = The most copies allowed is { $most }. Make fewer.
# in scale_bodies, passed to new
features-bodyops-pick-the-bodies-to-scale = Select the bodies to scale
# in scale_bodies, passed to new
features-bodyops-its-scale-is-not-a-number = The scale is not a number. Check the variables it uses.
# in scale_bodies, passed to new
features-bodyops-no-scale = invalid scale
# in scale_bodies, passed to new
features-bodyops-a-scale-is-more-than-0 = The scale must be more than 0. Type a factor such as 2 or 0.5.
# in scale_bodies, passed to not_on_sheet
features-bodyops-scale = Scale
# in scale_bodies, passed to occt_failure
features-bodyops-its-centre-could-not-be-found = The centre could not be found
# in scale_bodies, passed to occt_failure
features-bodyops-the-body-could-not-be-scaled = The body could not be scaled
# in faces_on_body, passed to Face
features-bodyops-the-face-it-moves = A selected face
# in faces_on_body, passed to else
features-bodyops-the-edge-it-moves = A selected edge
# in faces_on_body, passed to Some
features-bodyops-its-faces-and-edges-are-all = Select faces and edges on one body only
# in faces_on_body, passed to new
features-bodyops-missing-geometry = missing geometry
# in faces_on_body, passed to new
features-bodyops-a-face-or-an-edge-it = A selected face or edge no longer exists.
# in faces_moved, passed to not_on_sheet
features-bodyops-moving-faces = Moving faces
# in faces_moved, passed to failed
features-bodyops-the-faces-round-it-cannot-follow = The neighbouring faces cannot follow that move
# in faces_scaled, passed to new
features-bodyops-a-face-scales-by-0-or = Scale factors must be 0 or more, with at least one more than 0. Type a factor such as 2 or 0.5.
