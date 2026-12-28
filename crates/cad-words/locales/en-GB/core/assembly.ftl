### Text of crates/cad-core/src/assembly.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in display_name, passed to self
core-assembly-empty = Empty
# in display_name, passed to self
core-assembly-fully-defined = Fully Defined
# in display_name, passed to self
core-assembly-under-defined = Under Defined
# in display_name, passed to self
core-assembly-over-defined = Over Defined
# in display_name, passed to self
core-assembly-not-solved = Not Solved
# an error's message
core-assembly-kind-does-not-take-what = { $kind } cannot mate { $what }
# an error's message
core-assembly-a-distance-cannot-be-negative = a distance cannot be negative
# LimitsError::text: a mate's limits, in the Mate panel
core-assembly-enter-a-minimum-a-maximum-or = Enter a minimum, a maximum or both
# LimitsError::text
core-assembly-the-minimum-must-be-smaller = The minimum must be smaller than the maximum
# LimitsError::text
core-assembly-angle-limits-are-within-one-turn = Angle limits must be between -360° and 360°, and no more than 360° apart
# an error's message
core-assembly-an-angle-is-between-0-and = an angle must be between 0° and 180°
# in describe
core-assembly-a-flat-face = a flat face
# in describe
core-assembly-a-straight-edge = a straight edge
# in describe
core-assembly-a-vertex = a vertex
# in describe
core-assembly-a-round-face = a round face
# in describe: a cone's or a ring's face
core-assembly-a-tapered-face = a tapered or rounded face
# in describe
core-assembly-a-round-edge = a round edge
# in describe
core-assembly-a-spherical-face = a spherical face
# in describe
core-assembly-a-component = a component
# in equations, passed to Unsupported
core-assembly-a-and-b = { $a } and { $b }
# in constraint_of, passed to Err
core-assembly-a-component-is-gone = a mated component was deleted
core-assembly-a-pattern-places-its-copies-after = Unable to mate a pattern's copy to a component of the same pattern. Select a component outside the pattern.
# MateKind::shown: a mate, in the Mate panel's list and its own panel
core-assembly-coincident = Coincident
core-assembly-parallel = Parallel
core-assembly-perpendicular = Perpendicular
core-assembly-tangent = Tangent
core-assembly-concentric = Concentric
# MateKind::shown: the mate that holds two components as they are to each other
core-assembly-lock = Lock
core-assembly-distance = Distance
core-assembly-angle = Angle
# MateAlign::shown: which way a mate's two faces look
core-assembly-aligned = Aligned
core-assembly-anti-aligned = Anti-Aligned
