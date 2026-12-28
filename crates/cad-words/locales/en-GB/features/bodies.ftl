### Text of crates/cad-features/src/bodies.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in reached, passed to new
features-bodies-missing-geometry = missing geometry
# in reached, passed to new
features-bodies-the-bodies-it-is-limited-to = The selected bodies no longer exist
# in surfaces_apart, passed to occt_failure
features-bodies-does-not-build = could not be built
# in surfaces_apart, passed to occt_failure
features-bodies-its-surfaces-could-not-be-told = The separate surfaces could not be found
# in solids_apart, passed to occt_failure
features-bodies-its-solids-could-not-be-told = The separate solids could not be found
# in not_on_sheet, passed to new
features-bodies-sheet-metal = sheet metal
# in not_on_sheet, passed to new
features-bodies-tool-would-change-a-sheet-metal = { $tool } does not work on sheet metal, because it would change the thickness
# in lost_part, passed to String
features-bodies-trim-end-matches-the-result-had = { $trim_end_matches }. Part of a body was lost, because the bodies only just touch. Move or resize one so that they clearly overlap or are clearly apart.
# in naming_failure, passed to new
features-bodies-its-result-could-not-be-named = The result could not be named
# in boolean_unchecked, passed to occt_failure
features-bodies-the-words-could-not-be-made = The { $words } could not be made
# in not_valid, passed to new
features-bodies-the-words-is-not-a-valid = The { $words } is not a valid solid
# in reaching, passed to new
features-bodies-does-not-touch = does not reach a body
# in reaching, passed to new
features-bodies-the-cut-does-not-touch-the = The cut does not touch the bodies it is limited to
# in add_tool, passed to new
features-bodies-it-would-add-to-a-sheet = This would change the thickness of a sheet metal body. Turn off Merge.
# in cut_with, passed to occt_failure
features-bodies-the-cut-could-not-be-made = The cut could not be made
# in cut_with, passed to new
features-bodies-the-cut-does-not-touch-the-2 = The cut does not touch the model
# in removed: what failed, named in the sentence saying so ("The material it takes away could not
# be made")
features-bodies-material-it-takes-away = material to remove
# in add_tool: what failed, named in the sentence saying so ("The merge could not
# be made")
features-bodies-merge = merge
# in cut_with: what failed, named in the sentence saying so ("The cut could not
# be made")
features-bodies-cut = cut
