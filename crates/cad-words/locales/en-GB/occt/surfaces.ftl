### Text of crates/cad-occt/cpp/surfaces.cpp, moved unchanged:
### the bridge throws a failure in the user's words by its id (`words`, `said`),
### which cad_occt::surfaces::said reads. Each message's comment names the
### C++ function it is in.

# in offsetMade
occt-surfaces-a-face-comes-to-a-point = A face comes to a point, which cannot be offset

# in picked
occt-surfaces-a-face-it-was-given-is = A selected face no longer exists

# in offset_faces
occt-surfaces-pick-the-faces-to-offset = Select the faces to offset

# in delete_faces
occt-surfaces-nothing-would-be-left-keep-at = At least one face must remain

# in repaired
occt-surfaces-that-edge-lies-between-two-faces = That edge lies between two faces. Select an edge of a cut in a surface.

# in repaired
occt-surfaces-an-edge-it-was-given-is = A selected edge no longer exists

# in repaired
occt-surfaces-that-hole-runs-along-another-face = That hole touches another face. Only a hole inside one face can be filled.

# in repaired
occt-surfaces-nothing-either-side-of-that-cut = That cut cannot be filled. No edges continue across it.

# in carriedOn
occt-surfaces-its-surface-has-no-edge-to-fill-to = That cut cannot be filled. No edges continue across it, and the surface has no edge to fill up to.

# in carriedOn
occt-surfaces-carried-on-the-edges-either-side = The edges on each side of that cut would cross the face if extended. Select the edges next to it too.

# in carriedOn
occt-surfaces-that-edge-is-the-edge-of-its-surface = The surface ends at that edge, so there is nothing to fill.

# in repaired
occt-surfaces-the-faces-do-not-join-up = The faces could not be joined across that cut

# in repaired
occt-surfaces-running-its-sides-on-to-meet = Extending the sides would remove more of the surface, not fill the cut

# in remove_holes
occt-surfaces-the-surface-does-not-build-again = The surface could not be rebuilt without that cut

# in patch_faces
occt-surfaces-delete-and-patch-grows-the-faces = Delete and Patch does not work at an open edge. Use Delete and Fill instead.

# in patch_faces
occt-surfaces-the-faces-round-it-cannot-grow = The surrounding faces cannot be extended to close the gap. Use Delete and Fill instead.

# in solidOfShell
occt-surfaces-the-fill-does-not-close-the = The fill could not close the solid, because small gaps remain

# in fill_faces
occt-surfaces-nothing-would-be-left-to-fill = At least one face must remain to fill between

# in fill_faces
occt-surfaces-the-faces-leave-no-gap-to = The faces leave no gap to fill

# in fill_faces
occt-surfaces-the-gap-does-not-fill-its = The gap could not be filled. Its edges do not form one loop.

# in fill_faces
occt-surfaces-the-fill-does-not-close-the-2 = The fill could not close the solid, because it does not meet the faces around the gap

# in outwardAt
occt-surfaces-the-surface-folds-at-that-edge = The surface folds at that edge, so it cannot be extended

# in linearCorners
occt-surfaces-two-of-these-edges-meet-in = Linear extensions would cross at a corner between two of these edges. Use Same Surface, or extend one edge at a time.

# in rateOf
occt-surfaces-the-surface-does-not-go-on = The surface closes to a point at that edge, so it cannot be extended

# in faceOn
occt-surfaces-the-extension-has-no-area-extend = The extension is too small. Use a longer distance.

# in bezierCarried
occt-surfaces-carried-that-far-the-surface-folds = The surface would fold back if extended that far. Use a shorter distance, or Linear.

# in carryOn
occt-surfaces-same-surface-cannot-carry-on-a = Same Surface cannot extend a surface that is closed in that direction. Use Linear.

# in sameStrips
occt-surfaces-extended-that-far-the-surface-would = The surface would wrap onto itself if extended that far. Use a shorter distance.

# in grownAcross
occt-surfaces-extended-that-far-it-runs-into = The surface would run into its own edges if extended that far. Use a shorter distance, or select the edges beside it too.

# in grownAcross
occt-surfaces-same-surface-cannot-build-that = Same Surface cannot make that extension. Use a shorter distance, or Linear.

# in sameStrips
occt-surfaces-same-surface-cannot-carry-this-kind = Same Surface cannot extend this kind of surface. Use Linear.

# in extend_edges
occt-surfaces-type-how-far-it-extends = Type the extension distance

# in extend_edges
occt-surfaces-that-face-has-no-open-edge = That face does not have an open edge to extend

# in extend_edges
occt-surfaces-extend-surface-takes-open-edges-where = Select open edges, where the surface ends

# in extend_edges
occt-surfaces-pick-the-edges-to-extend = Select the edges to extend

# in crossingOf
occt-surfaces-the-curves-could-not-be-swept = The curves could not be swept onto the faces

# in split_faces
occt-surfaces-pick-the-faces-to-split = Select the faces to split

# in split_faces
occt-surfaces-that-sketch-has-no-curves-to = That sketch does not have any curves to split with

# in split_faces
occt-surfaces-the-sketchs-curves-cannot-be-swept = The sketch's curves could not be swept

# in split_faces
occt-surfaces-the-curves-miss-the-faces-swept = The curves miss the faces when projected from the sketch's plane

# in split_faces
occt-surfaces-a-curve-stops-inside-a-face = A curve stops inside a face. Draw it to the edge, or turn on Extend.

# in split_faces
occt-surfaces-a-curves-end-cannot-be-carried = A curve's end cannot be extended to the edge of the face

# in split_faces
occt-surfaces-carried-on-straight-a-curves-end = An extended curve would meet another curve before the edge of the face. Draw it to the edge.

# in split_faces
occt-surfaces-the-faces-could-not-be-split = The faces could not be split by the curves

# in split_faces
occt-surfaces-the-curves-do-not-split-every = The curves do not cross every selected face. They are projected at right angles to the sketch's plane.

# in split_faces
occt-surfaces-the-faces-split-by-the-curves = The faces split by the curves do not make a valid shape

# in mappedSurface
occt-surfaces-a-face-would-be-squashed-into = A face would collapse. Scale it less.

# in mappedSurface
occt-surfaces-a-curved-face-that-closes-on = Unable to scale this curved face unevenly. Set X, Y and Z to the same value.

# in mappedSurface
occt-surfaces-this-face-does-not-scale-by = This face cannot be scaled unevenly. Set X, Y and Z to the same value.

# in follow
occt-surfaces-a-curved-face-round-it-would = A neighbouring curved face would have to bend. Move along that face, or select it too.

# in follow
occt-surfaces-a-face-round-it-would-be = A neighbouring face would collapse. Move it a shorter distance.

# in follow
occt-surfaces-a-flat-face-round-it-would = A neighbouring flat face would have to bend. Move so that it stays flat, or select it too.

# in faceMove
occt-surfaces-its-move-is-not-a-number = The move is not a valid number. Check the variables it uses.

# in faceMove
occt-surfaces-it-would-turn-the-faces-inside = That would turn the faces inside out. Scale by more than 0.

# in faceMove
occt-surfaces-pick-the-faces-or-edges-to = Select the faces or edges to move

# in faceMove
occt-surfaces-an-edge-of-it-has-no = An edge could not be moved

# in faceMove
occt-surfaces-an-edge-would-be-squashed-to = An edge would shrink to nothing. Scale it less.

# in faceMove
occt-surfaces-a-curved-face-that-closes-to = Unable to scale a face that closes to a point unevenly. Set X, Y and Z to the same value.

# in faceMove
occt-surfaces-an-edge-of-it-does-not = An edge cannot be scaled unevenly. Set X, Y and Z to the same value.

# in faceMove
occt-surfaces-an-edge-running-from-it-is = A connected edge is curved. Only straight edges can stretch.

# in faceMove
occt-surfaces-an-edge-running-from-it-would = A connected edge would shrink to nothing. Move it a shorter distance.

# in move_faces
occt-surfaces-the-faces-round-it-cannot-follow = The neighbouring faces cannot follow that move. Move it a shorter distance.

# in move_faces
occt-surfaces-an-edge-would-leave-a-face = An edge would leave its neighbouring face. Move it a shorter distance, or select that face too.

# in move_faces
occt-surfaces-it-would-not-make-a-valid = That move would not leave a valid body. Move it a shorter distance, or select the neighbouring faces too.

# in move_faces
occt-surfaces-it-would-turn-the-body-inside = That move would turn the body inside out. Move it a shorter distance.

# in repaired
occt-surfaces-that-cut-runs-into-other-edges = That cut runs into other edges, so it cannot be filled

# in offsetRefused
occt-surfaces-a-face-of-these-comes-to = One of these faces comes to a point, which cannot be offset. Leave it out.

# in offsetRefused
occt-surfaces-these-faces-do-not-meet-edge = These faces do not all meet edge to edge. Offset each connected set separately.

# in offsetRefused
occt-surfaces-where-these-faces-meet-their-offsets = At { $distance } mm the offsets of these faces do not join. Offset fewer faces, or use a smaller distance.

# in offset_faces
occt-surfaces-distance-mm-is-more-than-the = { $distance } mm is too far for the tightest curve on these faces. Use a smaller distance or the other direction.

# in offset_faces
occt-surfaces-at-distance-mm-the-offsets-of = At { $distance } mm these faces would overlap where they meet. Offset fewer faces, or use a smaller distance.
