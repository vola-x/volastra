### Text of crates/cad-features/src/sheet/flange.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in face_shape, passed to occt_failure
features-sheet-flange-does-not-build = could not be built
# in face_shape, passed to occt_failure
features-sheet-flange-a-face-of-the-sheet-could = A face of the sheet could not be read
# in line_of, passed to refuse
features-sheet-flange-not-a-sheet-edge = not an edge of the sheet
# in line_of, passed to refuse
features-sheet-flange-a-flange-goes-on-a-straight = Select a straight outer edge of a flat panel
# in line_of, passed to refuse
features-sheet-flange-already-bent = already bent
# in line_of, passed to refuse
features-sheet-flange-that-edge-is-where-a-bend = A bend starts at that edge. Select an edge at the end of a panel.
# in line_of, passed to refuse
features-sheet-flange-not-square = not square
# in line_of, passed to refuse
features-sheet-flange-the-wall-at-that-edge-is = The wall at that edge is not at right angles to the sheet
# in line_of, passed to refuse
features-sheet-flange-a-flange-goes-along-the-end = Select an edge at the end of a panel, not across the sheet's thickness
# in end_at, passed to refuse
features-sheet-flange-not-a-bend = not a bend
# in end_at, passed to refuse
features-sheet-flange-it-meets-a-round-at-that = The flange meets a rounded corner that is not a bend
# in neighbour, passed to refuse
features-sheet-flange-the-bend-at-that-corner-could = The bend at that corner could not be read
# in prism, passed to occt_failure
features-sheet-flange-the-flange-could-not-be-built = The flange could not be built
# in add_by, passed to refuse
features-sheet-flange-runs-into-the-sheet = runs into the sheet
# in add_by, passed to refuse
features-sheet-flange-it-would-run-into-the-sheet = The flange would run into the sheet. Shorten it, or change its angle or position.
# in one_flange, passed to refuse
features-sheet-flange-edge-gone = edge already used
# in one_flange, passed to refuse
features-sheet-flange-an-edge-it-was-given-is = One of the edges was used by an earlier flange
# in one_flange, passed to refuse
features-sheet-flange-too-short = too short
# in one_flange, passed to refuse
features-sheet-flange-a-flange-this-length-is-all = The flange is too short for its bend. At this angle and radius it must be more than { $least } mm.
# in one_flange, passed to refuse
features-sheet-flange-hem-at-a-corner = hem at a corner
# in one_flange, passed to refuse
features-sheet-flange-a-hem-cannot-meet-another-fold = A hem cannot meet another fold at a corner yet. Use an offset to end it earlier.
# in one_flange, passed to refuse
features-sheet-flange-inside-corner = inside corner
# in one_flange, passed to refuse
features-sheet-flange-flanges-meeting-at-an-inside-corner = Flanges that meet at an inside corner of a panel are not supported yet
# in one_flange, passed to refuse
features-sheet-flange-nothing-is-left-of-that-edge = The bend and offsets use up the whole edge
# in one_flange, passed to refuse
features-sheet-flange-its-corners-leave-nothing-of-the = The flange is too narrow for its corners
# in one_flange, passed to refuse
features-sheet-flange-panel-too-narrow = panel too narrow
# in one_flange, passed to refuse
features-sheet-flange-the-panel-is-too-narrow-for = The panel is too narrow for this bend
# in one_flange, passed to refuse
features-sheet-flange-the-flange-would-leave-the-sheet = The flange would leave the sheet in pieces
# in edge_flange, passed to refuse
features-sheet-flange-no-length = no length
# in edge_flange, passed to refuse
features-sheet-flange-type-how-long-the-flange-is = Type the flange length
# in edge_flange, passed to refuse
features-sheet-flange-no-angle = no angle
# in edge_flange, passed to refuse
features-sheet-flange-a-flanges-angle-is-more-than = The flange angle must be more than 0° and at most 179°
# in build_flanges, passed to refuse
features-sheet-flange-no-radius = no radius
# in build_flanges, passed to refuse
features-sheet-flange-a-bend-radius-must-be-more = A bend radius must be more than zero
# in build_flanges, passed to refuse
features-sheet-flange-bad-offset = negative offset
# in build_flanges, passed to refuse
features-sheet-flange-an-edges-offset-cannot-be-negative = An edge's offset cannot be negative
# in build_flanges, passed to refuse
features-sheet-flange-no-gap = no gap at the corner
# in build_flanges, passed to refuse
features-sheet-flange-walls-at-a-corner-need-a = Walls at a corner need a gap of more than zero, or they could not be bent
# in build_flanges, passed to refuse
features-sheet-flange-no-edges = no edges
# in build_flanges, passed to refuse
features-sheet-flange-pick-the-edges-to-flange = Select the edges to flange
# in build_flanges, passed to refuse
features-sheet-flange-missing-geometry = missing geometry
# in build_flanges, passed to refuse
features-sheet-flange-something-it-was-given-is-gone = A selected face or edge no longer exists.
# in build_flanges, passed to refuse
features-sheet-flange-not-sheet-metal = not sheet metal
# in build_flanges, passed to refuse
features-sheet-flange-edge-flange-works-on-a-sheet = Edge Flange only works on sheet metal. Start with a Base Flange.
# in build_flanges, passed to refuse
features-sheet-flange-type-the-flanges-bend-radius = Type the flange's bend radius
# in build_flanges, passed to refuse
features-sheet-flange-bend-rule = bend rule
# in build_flanges, passed to refuse
features-sheet-flange-bad-relief = bad relief
# in build_flanges, passed to positive
features-sheet-flange-a-reliefs-width-must-be-more = A relief's width must be more than zero
# in build_flanges, passed to positive
features-sheet-flange-a-reliefs-depth-must-be-more = A relief's depth must be more than zero
# a pick in a reason
features-sheet-flange-the-edge-it-flanges = A selected edge
# in add_by, cut_by, one_flange: what failed, named in the sentence saying so ("The flange could not
# be made")
features-sheet-flange-flange = flange
