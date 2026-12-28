### Text of crates/cad-features/src/velar.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in velarium_words
features-velar-the-hole-does-not-fill = The hole could not be filled
# in velar, passed to new
features-velar-no-edges = no edges
# in velar, passed to new
features-velar-pick-the-edges-around-the-hole = Select the edges around the hole
# in velar, passed to occt_failure
features-velar-does-not-build = could not be built
# in velar, passed to occt_failure
features-velar-its-edges-cannot-be-read = The edges could not be read
# in fill_round, passed to failure
features-velar-the-fill-makes-no-face-within = The fill could not make a surface inside these edges
# in held_in, passed to new
features-velar-runs-away = could not follow the guides
# in held_in, passed to new
features-velar-the-fill-runs-far-past-its = The fill cannot pass through its edges and guides as they are. Remove a guide or select other edges.

## Velarium's failures as the user reads them (velarium_words): Velarium's own
## words, each with a capital. Velarium keeps its words apart from the
## catalogue (they go to Details).

# Velarium::Error::Sides
features-velar-velarium-sides = A fill needs at least one side
# Velarium::Error::Folds
features-velar-velarium-folds = The boundary crosses itself
# Velarium::Error::FewPoints
features-velar-velarium-few-points = Side { $side } has too few points
# Velarium::Error::Normals
features-velar-velarium-normals = Side { $side } has { $normals } normals for { $points } points
# Velarium::Error::Params
features-velar-velarium-params = Side { $side } has { $parameters } parameters for { $points } points
# Velarium::Error::Beside
features-velar-velarium-beside = Side { $side } has { $directions } directions beside it for { $points } points
# Velarium::Error::Curvature
features-velar-velarium-curvature = Side { $side } has { $curvatures } curvatures for { $points } points
# Velarium::Error::Open: the gap in millimetres
features-velar-velarium-open = Sides { $first } and { $second } do not meet: { $gap } mm apart
# Velarium::Error::Degenerate
features-velar-velarium-degenerate = Side { $side } does not have a length
# Velarium::Error::GuidePoints
features-velar-velarium-guide-points = Guide { $guide } does not have any points
# Velarium::Error::Degree
features-velar-velarium-degree = The degree must be 2 to 7, not { $degree }
# Velarium::Error::Singular
features-velar-velarium-singular = The surface could not be calculated from these edges and guides
# Velarium::Error::FewSections
features-velar-velarium-few-sections = A surface across curves needs two or more sections
# Velarium::Error::SectionEmpty
features-velar-velarium-section-empty = Section { $section } does not have any curves
# Velarium::Error::SectionsMixed
features-velar-velarium-sections-mixed = Some sections are closed and some are open. Select all closed or all open.
# Velarium::Error::GuideOff: how far off in millimetres, to three places
features-velar-velarium-guide-off = Guide { $guide } does not reach section { $section }: { $off } mm off
# Velarium::Error::GuideOrder
features-velar-velarium-guide-order = Guide { $guide } crosses the sections out of their order
