### Text of crates/cad-features/src/extrude.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in words, passed to self
features-extrude-blind = Blind
# in words, passed to self
features-extrude-mid-plane = Mid Plane
# in words, passed to self
features-extrude-through-all = Through All
# in words, passed to self
features-extrude-up-to-next = Up To Next
# in words, passed to self
features-extrude-up-to-vertex = Up To Vertex
# in words, passed to self
features-extrude-up-to-surface = Up To Surface
# in words, passed to self
features-extrude-up-to-body = Up To Body
# in words, passed to self
features-extrude-offset-from-surface = Offset From Surface
# in surface_of, passed to new
features-extrude-not-built = not supported yet
# in surface_of, passed to new
features-extrude-an-end-at-a-sketch-is = Ending at a sketch is not supported yet
# in way_of, passed to refusal
features-extrude-that-way-lies-in-the-profiles = That direction is in the same plane as the profile. Select a different direction.
# in started, passed to new
features-extrude-no-offset = no offset
# in started, passed to new
features-extrude-its-starts-offset-is-not-a = The start offset is not a number. Check the variables it uses.
# in started, passed to refusal
features-extrude-that-plane-is-not-parallel-to = That plane is not parallel to the profile. Select one that is, or use Offset.
# in started, passed to occt_failure
features-extrude-does-not-build = could not be built
# in started, passed to occt_failure
features-extrude-the-profile-could-not-be-moved = The profile could not be moved to its start
# in setup, passed to new
features-extrude-both-ways-already = already in both directions
# in setup, passed to new
features-extrude-mid-plane-goes-both-ways-it = Mid Plane already extrudes both ways
# in setup, passed to new
features-extrude-direction-2-cannot-end-mid-plane = Direction 2 cannot use Mid Plane
# in setup, passed to new
features-extrude-no-wall = a surface cannot be thin
# in setup, passed to new
features-extrude-a-surface-has-no-wall-to = A surface does not have a wall thickness. Set Result to Solid or Thin.
# in setup, passed to new
features-extrude-no-solid = no solid
# in setup, passed to new
features-extrude-there-is-no-solid-to-cut = There is no solid to cut
# in length, passed to second
features-extrude-for-direction-2 = {" "}for Direction 2
# in length, passed to new
features-extrude-no-length = no length
# in length, passed to new
features-extrude-where-it-ends-where-is-not = The end distance{ $where_ } is not a valid number. Check the variables it uses.
# in length_to, passed to new
features-extrude-type-how-far-it-extrudes-where = Type the extrude distance{ $where_ }
# in length_to
features-extrude-level-with = level with
# in length_to, passed to new
features-extrude-behind-the-profile = is behind the profile
# in length_to, passed to new
features-extrude-that-point-is-how-the-profile = That point is { $how } the profile{ $where_ }. Use Reverse or select another.
# in length_to, passed to new
features-extrude-nothing-in-its-way = no face to end at
# in length_to, passed to new
features-extrude-nothing-in-its-way-where-up = Up To Next found no face past the profile{ $where_ }
# in length_to, passed to new
features-extrude-the-body-is-behind-the-profile = The body is behind the profile{ $where_ }. Use Reverse.
# in length_to, passed to new
features-extrude-never-ends = never reaches the end
# in length_to, passed to new
features-extrude-that-face-runs-along-the-extrude = That face is parallel to the extrude{ $where_ }, so the extrude never reaches it
# in length_to, passed to new
features-extrude-that-face-is-behind-the-profile = That face is behind the profile{ $where_ }. Use Reverse or select another.
# in offset_surface, passed to occt_failure
features-extrude-that-face-cannot-be-offset = That face cannot be offset
# in offset_surface, passed to occt_failure
features-extrude-that-body-cannot-be-offset = That body cannot be offset
# in offset_toward, passed to occt_failure
features-extrude-that-face-cannot-be-offset-so = That face cannot be offset that far. Use a smaller offset.
# in trim_tools, passed to occt_failure
features-extrude-what-it-ends-at-could-not = The geometry it ends at could not be built
# in escapes, passed to end
features-extrude-the-body-does-not-close-off = The body does not cover the whole profile{ $where_ }. Select a larger one, or use Reverse.
# in escapes, passed to end
features-extrude-the-face-does-not-close-off = The face does not cover the whole profile{ $where_ }. Select a larger one, or use Reverse.
# in outside_of, passed to occt_failure
features-extrude-the-profile-cannot-be-flipped = The profile cannot be flipped
# in outside_of, passed to new
features-extrude-the-profile-covers-everything-it-could = The profile covers the whole body, so there is nothing outside it to cut
# in extrude, passed to new
features-extrude-total-length-of-extrusion-is-zero = The extrude does not have a length.
# in extrude, passed to new
features-extrude-no-angle = no angle
# in extrude, passed to new
features-extrude-its-draft-is-not-a-number = The draft angle is not a number. Check the variables it uses.
# in extrude, passed to new
features-extrude-too-steep = too steep
# in extrude, passed to new
features-extrude-a-draft-leans-less-than-89 = The draft angle must be less than 89°
# in extrude, passed to occt_failure
features-extrude-the-profile-makes-no-surface = The profile does not make a surface
# in extrude
features-extrude-the-draft-makes-a-hole-as = With this draft, a hole would be as wide as the outline. Use a smaller angle or a shorter extrude.
# in extrude, passed to else
features-extrude-the-draft-does-not-fit-the = The draft is too steep for this profile. Use a smaller angle or a shorter extrude.
# in extrude, passed to occt_failure
features-extrude-the-extrude-could-not-be-built = The extrude could not be built
# in extrude, passed to new
features-extrude-the-profile-does-not-make-a = The profile does not make a solid
# in extrude, passed to new
features-extrude-no-area = no area
# in extrude, passed to new
features-extrude-the-profile-has-no-area-to = The profile does not have an area to extrude
# in extrude, passed to occt_failure
features-extrude-does-not-end = could not be ended
# in extrude, passed to occt_failure
features-extrude-nothing-is-left-between-the-profile = The extrude ends where it starts, so it does not have a length
# in length_to: a point behind the profile
features-extrude-behind = behind
