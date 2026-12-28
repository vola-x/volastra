### Text of crates/cad-features/src/shell.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in faces_on_one_body, passed to new
features-shell-no-faces = no faces
# in faces_on_one_body, passed to new
features-shell-missing-geometry = missing geometry
# in faces_on_one_body, passed to new
features-shell-something-it-was-given-is-gone = A selected face or edge no longer exists.
# in run_apart, passed to new
features-shell-does-not-build = could not be built
# in shell, passed to new
features-shell-no-thickness = no thickness
# in shell, passed to new
features-shell-a-shell-needs-a-thickness = A shell needs a thickness
# in shell, passed to faces_on_one_body
features-shell-pick-the-faces-to-open = Select the faces to open
# in shell, passed to not_on_sheet
features-shell-a-shell = A shell
# in shell, passed to new
features-shell-not-a-solid = not a solid
# in shell, passed to new
features-shell-shell-works-on-a-solid-body = Shell only works on a solid body
# in shell, passed to new
features-shell-does-not-fit = does not fit
# in shell, passed to new
features-shell-walls-fmt-mm-thick-do-not = Walls { $fmt } mm thick do not fit in this body
# in shell, passed to new
features-shell-the-geometry-would-not-build = the geometry could not be built
# in shell, passed to new
features-shell-shell-could-not-make-walls-fmt = Shell could not make { $fmt } mm walls from this body's freeform faces, because their offsets do not meet
# in thick
features-shell-the-walls-do-not-fit-in = The walls do not fit in this body
# in draft, passed to new
features-shell-no-angle = no angle
# in draft, passed to new
features-shell-its-angle-is-not-a-number = The angle is not a number. Check the variables it uses.
# in draft, passed to new
features-shell-a-draft-needs-an-angle = A draft needs an angle
# in draft, passed to new
features-shell-too-small = too small
# in draft, passed to new
features-shell-a-draft-under-0-0058-leaves = The draft must be at least 0.0058°. A smaller one would not change the faces.
# in draft, passed to new
features-shell-too-steep = too steep
# in draft, passed to new
features-shell-a-draft-angle-is-less-than = The draft angle must be less than 89°
# in draft, passed to faces_on_one_body
features-shell-pick-the-faces-to-draft = Select the faces to draft
# in draft, passed to not_on_sheet
features-shell-a-draft = A draft
# in draft, passed to new
features-shell-draft-works-on-a-solid-body = Draft only works on a solid body
# in draft, passed to new
features-shell-neutral-drafted = neutral face selected
# in draft, passed to new
features-shell-the-neutral-planes-face-is-not = The neutral plane's own face cannot be drafted
# in draft, passed to new
features-shell-does-not-draft = could not be drafted
# in draft, passed to new
features-shell-a-face-that-comes-to-a = A face that comes to a point away from the neutral plane, such as a cone's tip, cannot be drafted
# in draft, passed to run_apart
features-shell-the-draft-could-not-be-built = The draft could not be built
# in draft, passed to occt_failure
features-shell-a-face-cannot-be-drafted-about = A face cannot be drafted about that neutral plane. It is parallel to the plane, or the angle is too steep.
# in draft, passed to occt_failure
features-shell-these-faces-do-not-draft-a = These faces could not be drafted. A face is parallel to the neutral plane, or the angle is too steep.
# in faces_on_one_body: a pick in a reason
features-shell-the-face-it-opens = A selected face
# in faces_on_one_body: a pick in a reason
features-shell-the-face-it-drafts = A selected face
# in without_rounds, passed to boolean_unchecked: what could not be made, in "The shell could not be made"
features-shell-shell = shell
# in skin_walls: walls thicker than a face they follow curves; $thickness and $radius in mm, $count how many faces
features-shell-shell-could-not-make-walls-tight = Shell could not make walls { $thickness } mm thick. { $count ->
    [one] { $count } face is
   *[other] { $count } faces are
} too tightly curved, with a smallest radius of { $radius } mm. The walls must be thinner than that.
# in kept_solid, passed to new
features-shell-not-outward = walls must go inward
# in kept_solid, passed to new
features-shell-faces-kept-solid-need-walls-inward = To keep faces solid, the walls must go inward
# in kept_solid, passed to faces_of_body_in
features-shell-the-face-it-keeps-solid = The face it keeps solid
# in kept_solid, passed to faces_of_body_in
features-shell-the-face-the-walls-follow = The face the walls follow
# in kept_solid, a pick's problem
features-shell-on-another-body-than-the = That face is on a different body from the open faces
# in kept_solid, a pick's problem
features-shell-it-is-picked-in-another-box = That face is also selected in another box. Select each face in only one box.
# in under_solid, passed to new
features-shell-the-faces-round-what-stays-solid = The walls cannot go under the faces kept solid. The surrounding faces cannot be extended to cover them.
# in under_solid, passed to new
features-shell-a-face-it-opens-is-grown = An open face is affected by the faces kept solid. Open a different face.
# in under_solid, passed to new
features-shell-the-walls-do-not-make-one = The walls under the faces kept solid do not make one solid
