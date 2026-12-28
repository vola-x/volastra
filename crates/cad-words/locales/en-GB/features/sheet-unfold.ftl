### Text of crates/cad-features/src/sheet/unfold.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# an error's message
features-sheet-unfold-cancelled = cancelled
# in occt: what failed, then OCCT's own words for it
features-sheet-unfold-what-then-occt = { $what }: { $raw }
# in root_face, passed to occt
features-sheet-unfold-a-face-could-not-be-read = A face could not be read
# in root_face, passed to refused
features-sheet-unfold-it-has-no-flat-face-to = The body does not have a flat face to flatten it from
# in enter_round, passed to refused
features-sheet-unfold-it-has-a-round-that-is = The body has a rounded face that is not a bend
# in enter_round, passed to refused
features-sheet-unfold-a-bend-has-no-length = A bend does not have a length
# in walk, passed to refused
features-sheet-unfold-the-sheet-closes-on-itself-a = The sheet is a closed loop. Add a rip so that it can be flattened.
# in outline, passed to occt
features-sheet-unfold-an-edge-could-not-be-read = An edge could not be read
# in outline, passed to occt
features-sheet-unfold-an-edge-could-not-be-laid = An edge could not be flattened
# in outline, passed to Refused
features-sheet-unfold-an-edge-could-not-be-laid-2 = An edge could not be flattened: { $g }
# in opposite, passed to refused
features-sheet-unfold-its-flat-face-could-not-be = The face of the flat pattern could not be read
# in opposite, passed to refused
features-sheet-unfold-it-is-not-one-thickness-here = The body is not the same thickness everywhere
# in same_outline, passed to occt
features-sheet-unfold-the-outline-could-not-be-read = The outline could not be read
# in same_outline, passed to refused
features-sheet-unfold-a-wall-here-is-not-square = A wall is not at right angles to the sheet, so the body cannot be flattened
# in outline_laid, passed to refused
features-sheet-unfold-it-is-not-a-sheet-metal = This is not a sheet metal body
# in outline_laid, passed to refused
features-sheet-unfold-it-is-not-one-solid = The body is not one solid
# in outline_laid, passed to refused
features-sheet-unfold-it-has-no-outline-to-lay = The body does not have an outline to flatten
# in outline_laid, passed to occt
features-sheet-unfold-its-flat-outline-does-not-close = The outline of the flat pattern is not closed
# in outline_laid, passed to Refused
features-sheet-unfold-its-flat-could-not-be-named = The flat pattern could not be named: { $e }
# in unfold, passed to occt
features-sheet-unfold-its-flat-outline-does-not-make = The outline of the flat pattern could not be made into a face
# in unfold, passed to refused
features-sheet-unfold-its-flat-outline-does-not-make-2 = The outline of the flat pattern could not be made into one face
# in unfold, passed to refused
features-sheet-unfold-its-flat-overlaps-itself-so-it = The flat pattern overlaps itself, so it cannot be cut from one piece
# in unfold, passed to occt
features-sheet-unfold-its-flat-could-not-be-built = The flat pattern could not be built
# in unfold, passed to refined
features-sheet-unfold-flat-pattern = flat pattern
# in shifted, passed to Refused
features-sheet-unfold-its-flat-could-not-be-moved = The flat pattern could not be moved: { $e }
# in split_at_seams, passed to not
features-sheet-unfold-no-seam = no rip
# in split_at_seams, passed to occt
features-sheet-unfold-the-flat-does-not-split = the flat pattern could not be split
# in split_at_seams, passed to occt
features-sheet-unfold-no-piece = no result
# in split_at_seams, passed to occt
features-sheet-unfold-the-pieces-do-not-join = the pieces could not be joined
# in with_makers, passed to occt
features-sheet-unfold-a-face-of-the-flat-could = A face of the flat could not be read
