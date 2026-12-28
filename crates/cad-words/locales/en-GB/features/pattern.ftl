### Text of crates/cad-features/src/pattern.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in not_a_number, passed to new
features-pattern-not-a-number = not a number
# in not_a_number, passed to new
features-pattern-its-what-is-not-a-number = The { $what ->
    [spacing] spacing
   *[angle] angle
} is not a number. Check the variables it uses.
# in linear_places, passed to new
features-pattern-no-count = no number of instances
# in linear_places, passed to new
features-pattern-a-pattern-needs-a-count = A pattern needs a count
# in linear_places, passed to new
features-pattern-nothing-to-copy = nothing to copy
# in linear_places, passed to new
features-pattern-nothing-to-copy-give-it-two = There is nothing to copy. Use two or more instances.
# in too_many, passed to new
features-pattern-too-many = too many
# in too_many, passed to new
features-pattern-a-pattern-makes-most-instances-at = A pattern can have at most { $most } instances. Make fewer.
# in circular_places, passed to new
features-pattern-a-circular-pattern-needs-two-or = A circular pattern needs two or more instances
# in circular_places, passed to new
features-pattern-no-axis = no axis
# in circular_places, passed to new
features-pattern-the-axis-has-no-direction = The axis does not have a direction
# in circular_places, passed to new
features-pattern-nothing-to-copy-every-instance-is = There is nothing to copy. Every instance is skipped.
# in compound, passed to occt_failure
features-pattern-does-not-build = could not be built
# in compound, passed to occt_failure
features-pattern-the-copies-do-not-build = The copies could not be built
# in merged, passed to new
features-pattern-sheet-metal = sheet metal
# in merged, passed to new
features-pattern-a-copy-would-add-to-a = A copy would change the thickness of a sheet metal body. Remove that body from Bodies to change.
# in pattern, passed to new
features-pattern-pick-the-bodies-to-copy = Select the bodies to copy
# in pattern, passed to new
features-pattern-pick-the-features-to-copy = Select the features to copy
# in pattern, passed to new
features-pattern-copies-itself = copies itself
# in pattern, passed to new
features-pattern-a-pattern-cannot-copy-itself = A pattern cannot copy itself
# in pattern, passed to new
features-pattern-something-it-uses-failed = something it uses failed
# in pattern, passed to new
features-pattern-a-feature-it-copies-did-not = A feature it copies could not be built, or has nothing to copy
# in pattern, passed to new
features-pattern-missing-geometry = missing geometry
# in pattern, passed to new
features-pattern-the-body-a-feature-it-copies = The body changed by a copied feature no longer exists
# in pattern, passed to new
features-pattern-pattern-features-of-one-body-that = Select features of one body that all add or all cut
# in pattern, passed to occt_failure
features-pattern-the-copies-could-not-be-cut = The copies could not be cut
# in pattern, top: what failed, named in the sentence saying so ("The pattern could not
# be made")
features-pattern-pattern = pattern
# in pattern: what failed, named in the sentence saying so ("The mixed could not
# be made")
features-pattern-mixed = mixed
