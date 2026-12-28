### Text of crates/cad-features/src/sheet/corners.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in occt, passed to occt_failure
features-sheet-corners-does-not-build = could not be built
features-sheet-corners-pick-the-short-edge-across-the = Select the short edge across the sheet at a corner, where two sides of a panel meet
# in through, passed to occt
features-sheet-corners-the-corner-could-not-be-cut = The corner could not be cut
# in corner_at, passed to refuse
features-sheet-corners-not-a-corner = not a corner
# in corner_at, passed to refuse
features-sheet-corners-both-sides-of-that-corner-must = Both sides of that corner must be straight. It may already have been broken.
# in corner_at, passed to refuse
features-sheet-corners-at-a-bend = at a bend
# in corner_at, passed to refuse
features-sheet-corners-a-bend-starts-at-that-corner = A bend starts at that corner. Break Corner works only between two free edges.
# in corner_at, passed to occt
features-sheet-corners-a-panel-could-not-be-read = A panel could not be read
# in corner_at, passed to refuse
features-sheet-corners-inside-corner = inside corner
# in corner_at, passed to refuse
features-sheet-corners-that-is-an-inside-corner-break = That is an inside corner. Break Corner works on outside corners only.
# in break_corner, passed to refuse
features-sheet-corners-no-size = no size
# in break_corner, passed to refuse
features-sheet-corners-type-how-much-of-the-corner = Type how much of the corner to remove
# in break_corner, passed to refuse
features-sheet-corners-no-corners = no corners
# in break_corner, passed to refuse
features-sheet-corners-pick-the-corners-to-break = Select the corners to break
# in break_corner, passed to Face
features-sheet-corners-the-face-it-breaks = A selected face
# in break_corner, passed to else
features-sheet-corners-the-edge-it-breaks = A selected edge
# in break_corner, passed to Some
features-sheet-corners-its-corners-are-all-on-one = Select corners on one body only
# in break_corner, passed to refuse
features-sheet-corners-missing-geometry = missing geometry
# in break_corner, passed to refuse
features-sheet-corners-something-it-was-given-is-gone = A selected face or edge no longer exists.
# in break_corner, passed to refuse
features-sheet-corners-not-sheet-metal = not sheet metal
# in break_corner, passed to refuse
features-sheet-corners-break-corner-works-on-a-sheet = Break Corner only works on sheet metal. On a solid, use Fillet or Chamfer.
# in break_corner, passed to refuse
features-sheet-corners-not-flat = not flat
# in break_corner, passed to refuse
features-sheet-corners-pick-a-flat-face-of-the = Select a flat face of the sheet
# in break_corner, passed to refuse
features-sheet-corners-too-big = too big
# in break_corner, passed to refuse
features-sheet-corners-that-is-too-big-for-every = That size is too big for every corner of the face. Use a smaller one.
# in break_corner, passed to refuse
features-sheet-corners-that-face-has-no-corner-between = That face does not have a corner between two free edges
# in break_corner, passed to refuse
features-sheet-corners-that-is-too-big-for-this = That size is too big for this corner. It needs { $along } mm of a side that is { $l2 } mm long.
# in break_corner, passed to refuse
features-sheet-corners-that-is-too-big-its-corners = That size is too big. The corners need { $used } mm of a side that is { $length } mm long.
# in break_corner, passed to refuse
features-sheet-corners-in-two = cuts the sheet in two
# in break_corner, passed to refuse
features-sheet-corners-that-would-cut-the-sheet-in = That would cut the sheet in two. Use a smaller size.
# in corner_relief, passed to refuse
features-sheet-corners-pick-the-corners-to-relieve = Select the corners to relieve
# in corner_relief, passed to refuse
features-sheet-corners-a-reliefs-size-must-be-more = A relief's size must be more than zero
# in corner_relief, passed to refuse
features-sheet-corners-corner-relief-works-on-a-sheet = Corner Relief only works on sheet metal
# in corner_relief, passed to refuse
features-sheet-corners-no-corner = not a corner
# in corner_relief, passed to refuse
features-sheet-corners-pick-the-short-edge-at-a = Select the short edge at a corner of a panel where two bends meet
# in corner_relief, passed to refuse
features-sheet-corners-a-relief-of-size-mm-is = A { $size } mm relief is too big for that corner. Its bends are only { $room } mm long.
# a pick in a reason
features-sheet-corners-the-edge-it-relieves = A selected edge
# in break_corner: what failed, named in the sentence saying so ("The corner could not
# be made")
features-sheet-corners-corner = corner
# in corner_relief, passed to picked: a face standing for its corners
features-sheet-corners-the-face-it-relieves = A selected face
# in corner_relief, passed to refuse
features-sheet-corners-no-corner-of-that-face-is-where = That face has no corner where two bends meet. Select a panel with bends on two of its sides, or the short edge at the corner.
