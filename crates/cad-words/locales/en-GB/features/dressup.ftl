### Text of crates/cad-features/src/dressup.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# Which edges, in why a fillet or chamfer did not build: the one picked, or all of them
features-dressup-all-of-n = { $n ->
    [1] its edge
   *[other] all { $n } of its edges
}
# Which body the edges are on, where they are on several: "on Body2". Follows the sentence's words directly, so it starts with a space
features-dressup-on-body = {" "}on { $body }
# A fillet's few words for its card, when its radius does not fit
features-dressup-the-radius-does-not-fit = the radius does not fit
# $radius in mm; $edges: features-dressup-all-of-n; $on: features-dressup-on-body, or nothing
features-dressup-the-radius-mm-does-not-fit = The { $radius } mm radius does not fit { $edges }{ $on }.
# $radius in mm; $on: features-dressup-on-body, or nothing
features-dressup-a-radius-mm-fillet-makes-a-broken = A { $radius } mm fillet does not work here{ $on }. Try another radius, fewer edges, or the edges past the corner where the round stops.
# A chamfer's few words for its card, when its size does not fit
features-dressup-the-size-does-not-fit = the size does not fit
# $size in mm; $edges: features-dressup-all-of-n; $on: features-dressup-on-body, or nothing
features-dressup-the-size-mm-chamfer-does-not-fit = The { $size } mm chamfer does not fit { $edges }{ $on }.
# in edges_on_one_body, passed to new
features-dressup-no-edges = no edges
# in edges_on_one_body, passed to new
features-dressup-the-edge-it-rounds = A selected edge
# in edges_on_one_body: a pick in a reason
features-dressup-the-edge-it-chamfers = A selected edge
# in edges_on_one_body, passed to new
features-dressup-missing-geometry = missing geometry
# in edges_on_one_body, passed to new
features-dressup-something-it-was-given-is-gone = A selected face or edge no longer exists.
# in through_the_sheet, passed to new
features-dressup-sheet-metal = sheet metal
# in through_the_sheet, passed to new
features-dressup-on-sheet-metal-a-tool-goes = On sheet metal, select the short edges across the sheet to { $tool ->
    [fillet] fillet
   *[chamfer] chamfer
}. Along the face, the sheet would no longer lie flat.
# in still_square, passed to new
features-dressup-that-tool-would-not-stay-square = That { $tool ->
    [fillet] fillet
   *[chamfer] chamfer
} would not be at right angles to the sheet, so the body could no longer be flattened
# in fillet, passed to new
features-dressup-no-radius = no radius
# in fillet, passed to new
features-dressup-a-fillets-radius-must-be-more = The fillet radius must be more than 0
# in fillet, passed to new
features-dressup-each-edge-needs-its-radii = Every edge needs a radius
# in fillet, passed to new
features-dressup-it-rounds-no-edges-pick-some = Select edges to round
# in round_one, passed to new
features-dressup-on-sheet-metal-a-fillet-keeps = On sheet metal, a fillet must have the same radius along its whole length
# in round_one, passed to new
features-dressup-does-not-build = could not be built
# in round_one, passed to new
features-dressup-the-fillet-could-not-be-built = The fillet could not be built
# in chamfer, passed to new
features-dressup-no-size = no size
# in chamfer, passed to new
features-dressup-a-chamfers-size-must-be-more = The chamfer size must be more than 0
# in chamfer, passed to new
features-dressup-a-chamfers-angle-is-less-than = The chamfer angle must be less than 90°
# in chamfer, passed to new
features-dressup-it-chamfers-no-edges-pick-some = Select edges to chamfer
# in chamfer_one, passed to new
features-dressup-the-chamfer-could-not-be-built = The chamfer could not be built
# A fillet's few words for its card, when the faces of an edge picked meet smoothly
features-dressup-no-corner-to-round = no corner to round
# $edges: features-dressup-all-of-n; $on: features-dressup-on-body, or nothing
features-dressup-the-faces-meet-smoothly-along-so = The faces meet smoothly along { $edges }{ $on }. Select edges where the faces meet at an angle.
