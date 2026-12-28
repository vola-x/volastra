### Text of crates/cad-features/src/loft.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

features-loft-a-guide-is-a-curve-a = Select a sketch, a sketch curve or an edge for the guide
# in failure, passed to new
features-loft-does-not-build = could not be built
# in loft, passed to new
features-loft-a-surface = makes a surface
# in loft, passed to new
features-loft-a-loft-through-curves-makes-a = A loft through curves can only be a surface. Set Result to Surface.
# in loft, passed to new
features-loft-not-closed = not closed
# in loft, passed to new
features-loft-a-loft-through-curves-cannot-close = A loft through curves cannot be closed yet. Select the first curve again as the last.
# in loft, passed to new
features-loft-no-wall = a surface cannot be thin
# in loft, passed to new
features-loft-a-surface-has-no-wall-to = A surface does not have a wall thickness. Set Result to Solid or Thin.
# in loft, passed to new
features-loft-too-few-profiles = too few profiles
# in loft, passed to new
features-loft-a-loft-needs-two-or-more = A loft needs two or more profiles
# in loft, passed to new
features-loft-not-with-guides = not with guides
# in loft, passed to new
features-loft-a-thin-loft-takes-no-guide = A thin loft cannot have guide curves yet. Make it Solid or Surface.
# in loft, passed to new
features-loft-a-ruled-loft-goes-straight-between = A ruled loft cannot have guide curves
# in loft, passed to new
features-loft-a-closed-loft-takes-no-guide = A closed loft cannot have guide curves yet
# in loft, passed to new
features-loft-one-region-each = more than one region
# in loft, passed to new
features-loft-a-thin-lofts-profiles-are-one = Each profile of a thin loft must be one region or one chain of curves
# in loft, passed to new
features-loft-closed-and-open = closed and open
# in loft, passed to new
features-loft-a-thin-lofts-profiles-are-all = A thin loft's profiles must be all closed or all open
# in loft, passed to new
features-loft-open-profile = open profile
# in loft, passed to new
features-loft-a-profile-is-open-so-it = A profile is open, so it can only make a surface. Set Result to Surface.
# in loft, passed to one_region
features-loft-each-profile-is-one-region = Select one region of the sketch for each profile
# in loft, passed to failure
features-loft-these-profiles-do-not-loft-along = These profiles could not be lofted along those guides
# in loft, passed to occt_failure
features-loft-these-profiles-do-not-loft = These profiles could not be lofted
# in loft, passed to occt_failure
features-loft-its-holes-do-not-loft = The holes in the profile could not be lofted
# in loft, passed to new
features-loft-no-solid = no solid
# in loft, passed to new
features-loft-there-is-no-solid-to-cut = There is no solid to cut
# in lofted, passed to Failed
features-loft-cad-features-the-lofts-thread-did = The loft stopped unexpectedly
# in hollow, passed to occt_failure
features-loft-its-holes-could-not-be-taken = The holes could not be cut out
# in hollow, passed to new
features-loft-its-holes-take-the-whole-of = The holes cover the whole profile
