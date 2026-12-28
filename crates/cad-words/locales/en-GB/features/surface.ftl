### Text of crates/cad-features/src/surface.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in with_rims, passed to pick
features-surface-that-edge = That edge
# in given_edge, passed to refusal
features-surface-that-edge-cannot-be-used = That edge cannot be used
# in given_edge, passed to refusal
features-surface-that-sketch-is-gone-pick-it = That sketch no longer exists. Select another.
# in given_edge, passed to refusal
features-surface-that-curve-is-no-longer-in = That curve is no longer in its sketch. Select it again.
# in given_edge, passed to refusal
features-surface-a-construction-curve-is-for-reference = That is a construction curve. Select a normal curve.
# in given_edge, passed to refusal
features-surface-that-curve-did-not-build-or = That curve failed or no longer exists. Select another.
# in given_edge, passed to refusal
features-surface-that-edge-is-no-longer-on = That edge is no longer on its curve. Select it again.
# in ends_of, passed to occt_failure
features-surface-does-not-build = could not be built
# in ends_of, passed to occt_failure
features-surface-its-curves-cannot-be-read = The curves could not be read
# in run_apart, passed to Failed
features-surface-cad-features-the-surfaces-thread-did = The surface stopped unexpectedly
# in boundary, passed to new
features-surface-too-few-curves = too few curves
# in boundary, passed to new
features-surface-a-boundary-surface-takes-two-or = Select two or more curves for a boundary surface
# in boundary, passed to new
features-surface-closed-curves = closed curves
# in boundary, passed to new
features-surface-a-closed-curve-goes-with-closed = Closed curves must all be in one direction, with open curves across them
# in boundary, passed to failure
features-surface-these-curves-make-no-surface = No surface could be made from these curves
# in boundary, passed to new
features-surface-do-not-meet = do not meet
# in boundary, passed to new
features-surface-the-first-and-last-curves-of = The first and last curves of each direction must meet end to end all round
# in basket, passed to Some
features-surface-direction-rib-way-s-curve-j = Curve { $j } of Direction { $rib_way } does not touch curve { $i } of Direction { $hoop_way }. Every open curve must cross every closed curve.
# in fill, passed to new
features-surface-no-edges = no edges
# in fill, passed to new
features-surface-pick-the-edges-around-the-hole = Select the edges around the hole
# in fill, passed to closes
features-surface-the-edges-do-not-close-pick = The edges are not a closed loop. Select edges all the way round.
# in fill, passed to else
features-surface-the-edges-must-meet-end-to = The edges must meet end to end in one loop
# in fill, passed to failure
features-surface-the-hole-does-not-fill = The hole could not be filled
# in read_guides, passed to refusal
features-surface-a-guide-cannot-be-one-of = An edge of the fill cannot also be a guide
# in read_guides, passed to refusal
features-surface-a-guide-is-a-curve-or = A guide must be a curve or a point
# in guide_curve, passed to refusal
features-surface-that-curve-cannot-be-used = That curve cannot be used
features-surface-its-joined-curves-no-longer-meet = The joined curves no longer meet. Join them again.
# in knit, passed to new
features-surface-missing-geometry = missing geometry
# in knit, passed to new
features-surface-something-it-was-given-is-gone = A selected face or edge no longer exists.
# in knit, passed to new
features-surface-no-surfaces = no surfaces
# in knit, passed to new
features-surface-pick-the-surfaces-to-knit = Select the surfaces to knit
# in knit, passed to failure
features-surface-these-surfaces-do-not-knit = These surfaces could not be knitted together
# in knit, passed to failure
features-surface-these-surfaces-do-not-close-a = These surfaces do not enclose a volume
# in projected, passed to new
features-surface-two-sketches = two sketches
# in projected, passed to new
features-surface-a-projected-curve-takes-two-sketches = Select two sketches
# in projected, passed to new
features-surface-a-projected-curve-takes-two-different = Select two different sketches
# in projected, passed to new
features-surface-no-curves = no curves
# in projected
features-surface-its-first-sketch-has-no-curves = The first sketch does not have any curves
# in projected, passed to else
features-surface-its-second-sketch-has-no-curves = The second sketch does not have any curves
# in projected, passed to failure
features-surface-the-two-sketches-curves-do-not = No curve could be made from the two sketches
# in projected, passed to new
features-surface-the-sketches-curves-do-not-cross = The two sketches' curves do not cross when projected
# in given_edge, passed to refusal: a pick in a curve's box that is no curve
features-surface-that-is-not-a-curve-or = That is not a curve or an edge
