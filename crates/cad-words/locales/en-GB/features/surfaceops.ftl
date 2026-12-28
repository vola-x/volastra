### Text of crates/cad-features/src/surfaceops.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in failed, passed to occt_failure
features-surfaceops-the-geometry-would-not-build = the geometry could not be built
# in offsettable, passed to failed
features-surfaceops-its-surfaces-do-not-offset = The surfaces could not be offset
# in thickened, passed to new
features-surfaceops-thickness-mm-is-thicker-than-the = { $thickness } mm is too thick for the surface's tightest curve. Use a smaller thickness or the other direction.
# in thickened, passed to new
features-surfaceops-comes-to-a-point = comes to a point
# in thickened, passed to new
features-surfaceops-the-surface-comes-to-a-point = The surface comes to a point, which cannot be thickened. Cut the point off first.
# in thickened, passed to boolean_named
features-surfaceops-thickened-sides = thickened sides
# in thicken, passed to new
features-surfaceops-no-thickness = no thickness
# in thicken, passed to new
features-surfaceops-type-how-thick = Type how thick
# in thicken, passed to new
features-surfaceops-not-a-surface = not a surface
# in thicken, passed to new
features-surfaceops-id-is-a-solid-thicken-takes = { $id } is a solid. Select surfaces to thicken.
# in thicken, passed to new
features-surfaceops-a-closed-surface = a closed surface
# in thicken, passed to new
features-surfaceops-that-surface-is-closed-knit-it = That surface is already closed. To fill it, use Knit with Result set to Solid.
# in thicken, passed to new
features-surfaceops-nothing-to-thicken = nothing to thicken
# in thicken, passed to new
features-surfaceops-pick-the-surfaces-to-thicken = Select the surfaces to thicken
# in thicken, passed to failed
features-surfaceops-it-does-not-build = This feature could not be built
# in thicken, passed to new
features-surfaceops-does-not-touch = does not reach a body
# in thicken, passed to new
features-surfaceops-it-cuts-into-no-solid-thicken = The thickened surface does not cut any solid. Reverse the direction, or make a new body.
# in thicken, passed to boolean_named
features-surfaceops-thickened-solids = thickened solids
# in thicken, passed to new
features-surfaceops-it-does-not-merge-with-the = The result could not be merged with the solids it touches. Make a new body instead.
# in thicken, passed to new
features-surfaceops-it-does-not-cut-the-solids = The cut could not be made in the solids it touches. Use a smaller thickness, or make a new body.
# in offset_surface, passed to new
features-surfaceops-no-faces = no faces
# in offset_surface, passed to new
features-surfaceops-pick-the-faces-to-offset = Select the faces to offset
# in offset_surface, passed to new
features-surfaceops-no-distance = no distance
# in offset_surface, passed to new
features-surfaceops-its-distance-is-not-a-number = The distance is not a number. Check the variables it uses.
# in offset_surface, passed to pick
features-surfaceops-the-face-it-offsets = A selected face
# in offset_surface, passed to Some
features-surfaceops-the-face-it-offsets-is-gone = A selected face no longer exists. Select it again.
# in offset_surface, passed to failed
features-surfaceops-these-faces-do-not-offset = These faces could not be offset
# in delete_face, passed to new
features-surfaceops-pick-the-faces-to-delete = Select the faces to delete
# in delete_face, passed to new
features-surfaceops-missing-geometry = missing geometry
# in delete_face, passed to new
features-surfaceops-a-face-it-was-given-is = A selected face no longer exists.
# in delete_face, passed to not_on_sheet
features-surfaceops-delete-face = Delete Face
# in delete_face, passed to failed
features-surfaceops-these-faces-do-not-delete = These faces could not be deleted
# in delete_face, passed to failed
features-surfaceops-the-faces-round-it-cannot-grow = The surrounding faces cannot be extended to close the gap
# in delete_face, passed to failed
features-surfaceops-the-gap-does-not-fill = The gap could not be filled
# in repair_surface, passed to new
features-surfaceops-no-edges = no edges
# in repair_surface, passed to new
features-surfaceops-pick-an-edge-of-each-cut = Select an edge of each cut to fill back
# in repair_surface, passed to pick
features-surfaceops-the-edge-of-the-cut-it = The edge of the cut it fills back
# in repair_surface, passed to new
features-surfaceops-an-edge-it-was-given-is = A selected edge no longer exists.
# in repair_surface, passed to not_on_sheet
features-surfaceops-repair-surface = Repair Surface
# in repair_surface, passed to new
features-surfaceops-repair-surface-fills-back-what-was = Repair Surface only works on surfaces. That edge belongs to a solid.
# in repair_surface, passed to failed
features-surfaceops-that-hole-does-not-fill-back = That hole could not be filled
# in split_surface, passed to new
features-surfaceops-pick-the-faces-to-split = Select the faces to split
# in split_surface, passed to refusal
features-surfaceops-a-3d-sketch-has-no-plane = A 3D sketch does not work here. Select a sketch on a plane.
# in split_surface, passed to Refusal
features-surfaceops-that-sketch-has-no-curves-to = That sketch does not have any curves to split with
# in split_surface, passed to new
features-surfaceops-sheet-metal = sheet metal
# in split_surface, passed to new
features-surfaceops-split-surface-does-not-work-on = Split Surface does not work on a sheet metal body yet
# in split_surface, passed to failed
features-surfaceops-the-curves-do-not-split-the = The curves could not split the faces
# in extend_surface, passed to new
features-surfaceops-type-how-far-it-extends = Type the extension distance
# in extend_surface, passed to new
features-surfaceops-pick-the-edges-to-extend = Select the edges to extend
# in extend_surface, passed to Face
features-surfaceops-the-face-it-extends = A selected face
# in extend_surface, passed to else
features-surfaceops-the-edge-it-extends = A selected edge
# in extend_surface, passed to new
features-surfaceops-extend-surface-grows-a-surface-that = Select an edge of a surface
# in extend_surface, passed to failed
features-surfaceops-it-does-not-extend-that-far = The surface could not be extended that far
# a pick in a reason
features-surfaceops-the-face-it-deletes = A selected face
# a pick in a reason
features-surfaceops-the-face-it-splits = A selected face
# in thicken: what failed, named in the sentence saying so ("The merge could not
# be made")
features-surfaceops-merge = merge
# in thicken: what failed, named in the sentence saying so ("The cut could not
# be made")
features-surfaceops-cut = cut
