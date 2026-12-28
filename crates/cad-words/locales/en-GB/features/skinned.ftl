### Text of crates/cad-features/src/skinned.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in facts_of, passed to failure
features-skinned-its-curves-cannot-be-read = The curves could not be read
# in guide_points, passed to failure
features-skinned-a-guide-cannot-be-read = A guide could not be read
# in edges_with_facts, passed to failure
features-skinned-a-curve-cannot-be-read = A curve could not be read
# in build
features-skinned-the-surface-does-not-build = The surface could not be built
# in build, passed to new
features-skinned-does-not-build = could not be built
# in build, passed to failure
features-skinned-the-surface-makes-no-face-between = No surface could be made between these curves
# in loft, passed to failure
features-skinned-these-curves-make-no-surface = No surface could be made from these curves
# in loft, passed to new
features-skinned-too-few-profiles = too few profiles
# in loft, passed to new
features-skinned-a-loft-needs-two-or-more = A loft needs two or more sections. These curves are all joined end to end.
# in boundary, passed to new
features-skinned-too-few-curves = too few curves
# in boundary, passed to new
features-skinned-a-boundary-surface-takes-two-or = Select two or more curves for a boundary surface
# in boundary_of, passed to new
features-skinned-these-curves-run-on-from-one = These curves join into one curve. Select another curve opposite it.
# in boundary_of
features-skinned-curves-that-touch-at-a-corner = {"."} Curves that touch at a corner are separate. Click a highlighted link to join them.
# in boundary_of, passed to new
features-skinned-each-open-curve-must-cross-every = Each open curve must cross every closed one. One does not.
# in boundary_of, passed to new
features-skinned-closed-curves = closed curves
# in boundary_of, passed to new
features-skinned-a-closed-curve-goes-with-closed = Closed curves must all be in one direction, with open curves across them
# in boundary_of
features-skinned-direction-1 = Direction 1
# in boundary_of
features-skinned-direction-2 = Direction 2
# in boundary_of, passed to new
features-skinned-do-not-meet = do not meet
# in boundary_of, passed to new
features-skinned-word-s-word2-curve-and-y = { $word }'s { $word2 ->
    [first] first
   *[last] last
} curve and { $y }'s { $y2 ->
    [first] first
   *[last] last
} curve do not meet: { $d } mm apart{ $corner_hint }
# in boundary_of, passed to new
features-skinned-the-first-and-last-curves-of = The first and last curves of each direction must meet all round{ $corner_hint }
