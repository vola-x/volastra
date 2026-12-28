### Text of crates/cad-features/src/sheet/base.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in chain, passed to refuse
features-sheet-base-branched-profile = the profile branches
# in chain, passed to refuse
features-sheet-base-its-profile-branches-a-sheets-profile = The profile branches. It must be one chain of curves.
# in chain, passed to refuse
features-sheet-base-several-profiles = more than one profile
# in chain, passed to refuse
features-sheet-base-its-sketch-has-several-open-chains = The sketch has several open chains. The profile must be one chain.
# in chain, passed to refuse
features-sheet-base-its-sketch-has-curves-apart-from = The sketch has extra curves. The profile must be one chain.
# in curve_in_sketch, passed to refuse
features-sheet-base-not-lines-and-arcs = not lines and arcs
# in curve_in_sketch, passed to refuse
features-sheet-base-a-sheets-open-profile-takes-lines = An open profile for sheet metal can only contain lines and arcs
# in section, passed to refuse
features-sheet-base-not-tangent = not tangent
# in section, passed to refuse
features-sheet-base-an-arc-in-a-sheets-profile = Every arc in the profile must be tangent to the next curve
# in section, passed to refuse
features-sheet-base-turns-back = profile folds back
# in section, passed to refuse
features-sheet-base-its-profile-turns-back-on-itself = The profile folds back on itself. A bend must be less than 180°.
# in section, passed to refuse
features-sheet-base-too-short = too short
# in section, passed to refuse
features-sheet-base-a-straight-in-its-profile-is = A straight line in the profile is too short for the bends at its ends
# in section, passed to refuse
features-sheet-base-too-tight = radius too small
# in section, passed to refuse
features-sheet-base-an-arc-in-its-profile-is = An arc in the profile has a radius too small for the thickness
# in section, passed to refuse
features-sheet-base-no-flat = no straight line
# in section, passed to refuse
features-sheet-base-its-profile-has-no-straight-a = The profile needs at least one straight line
# in edge_of, passed to new
features-sheet-base-does-not-build = could not be built
# in edge_of, passed to new
features-sheet-base-its-section-could-not-be-drawn = The section could not be drawn
# in section_wire, passed to refuse
features-sheet-base-empty-profile = empty profile
# in section_wire, passed to refuse
features-sheet-base-its-profile-has-no-curves = The profile does not have any curves
# in closed_wire, passed to occt_failure
features-sheet-base-its-section-does-not-close = The section is not closed
# in base_flange, passed to refuse
features-sheet-base-no-thickness = no thickness
# in base_flange, passed to refuse
features-sheet-base-the-thickness-must-be-more-than = The thickness must be more than zero
# in base_flange, passed to refuse
features-sheet-base-no-radius = no radius
# in base_flange, passed to refuse
features-sheet-base-the-bend-radius-must-be-more = The bend radius must be more than zero
# in base_flange, passed to refuse
features-sheet-base-bend-rule = bend rule
# in base_flange, passed to refuse
features-sheet-base-its-profile-does-not-make-one = The profile could not make one solid sheet
# in plate, passed to occt_failure
features-sheet-base-the-sheet-could-not-be-built = The sheet could not be built
# in plate, passed to refuse
features-sheet-base-its-profile-has-no-area = The profile does not have an area
# in bent, passed to refuse
features-sheet-base-no-depth = no depth
# in bent, passed to refuse
features-sheet-base-an-open-profile-needs-a-depth = An open profile needs a depth
