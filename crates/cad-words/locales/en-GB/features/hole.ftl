### Text of crates/cad-features/src/hole.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in sizes, passed to ok_or_else
features-hole-size-is-not-an-iso-metric = { $size } is not an ISO metric size
# in profile, passed to Err
features-hole-hole-error-hole-cut-diameter-too = The hole cut diameter is too small
# in profile, passed to Err
features-hole-hole-error-hole-cut-depth-must = The hole cut depth must be less than the hole depth
# in profile, passed to ok_or
features-hole-hole-error-invalid-countersink = Hole error: Invalid countersink
# in places, passed to new
features-hole-missing-geometry = missing geometry
# in places, passed to new
features-hole-the-sketch-of-its-places-is = The sketch with the hole positions no longer exists
# in places, passed to new
features-hole-no-normal = face not usable
# in places, passed to new
features-hole-the-face-the-holes-go-on = Holes cannot be placed on that face
# in hole, passed to new
features-hole-no-such-size = unknown size
# in hole, passed to new
features-hole-no-places = no positions
# in hole, passed to at
features-hole-its-sketch-has-no-points-to = The sketch does not have any points for the holes
# in hole
features-hole-click-on-the-face-where-each = Click a face to place each hole
# in hole, passed to new
features-hole-not-a-place = invalid position
# in hole, passed to new
features-hole-a-holes-place-is-not-a = A hole's position is not a valid number. Check the variables it uses.
# in hole, passed to new
features-hole-the-plane-the-holes-are-on = Holes cannot be placed on that plane
# in hole, passed to new
features-hole-nothing-under-it = no body to cut
# in hole, passed to new
features-hole-no-solid-body-is-under-the = No solid body is under the holes
# in hole, passed to new
features-hole-no-depth = no depth
# in hole, passed to new
features-hole-its-depth-is-not-a-number = The depth is not a number. Check the variables it uses.
# in hole, passed to new
features-hole-a-hole-needs-a-depth = A hole needs a depth
# in hole
features-hole-the-counterbore-is-deeper-than-the = The counterbore is deeper than the hole. Make the hole deeper, or use Through All.
# in hole, passed to else
features-hole-the-hole-does-not-fit-there = The hole does not fit there
# in hole, passed to new
features-hole-does-not-fit = does not fit
# in hole, passed to new
features-hole-does-not-touch = does not reach a body
# in hole, passed to new
features-hole-the-holes-do-not-reach-the = The holes do not reach the body. Move them onto it or make them deeper.
# in hole, passed to new
features-hole-the-holes-do-not-reach-the-2 = The holes do not reach the bodies they are limited to
# in drilled, passed to occt_failure
features-hole-does-not-build = could not be built
# in drilled, passed to occt_failure
features-hole-the-holes-could-not-be-cut = The holes could not be cut
