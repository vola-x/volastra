### Text of crates/cad-features/src/lib.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in set_number, passed to Err
features-lib-its-end-is-no-length = The end does not use a distance
# in set_number, passed to Err
features-lib-an-extrude-of-0-mm-makes = The depth of an extrude must be more than 0 mm
# in set_number, passed to Err
features-lib-a-radius-of-value-mm-is = The radius must be more than 0, but it is { $value } mm
# in set_number, passed to Err
features-lib-a-chamfer-of-value-mm-is = The chamfer must be more than 0, but it is { $value } mm
# in set_number, passed to Err
features-lib-walls-value-mm-thick-are-no = The wall thickness must be more than 0, but it is { $value } mm
# in set_number, passed to Err
features-lib-a-draft-of-value-is-no = The draft angle must be more than 0°, but it is { $value }°
# in set_number, passed to Err
features-lib-it-goes-through-all-it-has = A Through All hole does not have a depth
# in set_number, passed to Err
features-lib-a-hole-value-mm-deep-is = The hole depth must be more than 0, but it is { $value } mm
# in set_number, passed to ok_or
features-lib-it-has-no-second-direction = This feature does not have a second direction
# in set_number, passed to Err
features-lib-instances-0-mm-apart-are-one = Instances 0 mm apart would be in the same place
# in set_number, passed to Err
features-lib-a-turn-of-value-is-no = The angle must be more than 0°, but it is { $value }°
# in set_number, passed to Err
features-lib-it-moves-along-nothing-it-has = Nothing is selected to move along, so there is no distance
# in set_number, passed to Err
features-lib-it-turns-nothing-it-has-no = This feature does not rotate, so it does not have an angle
# in set_number, passed to map_err
features-lib-p-cannot-follow-a-variable = { $p } cannot follow a variable
# in set_number, passed to Err
features-lib-it-scales-along-no-line-through = There is no line to scale along
# in set_number, passed to Err
features-lib-it-turns-about-no-line-through = There is no line to rotate about
# in set_number, passed to Err
features-lib-its-second-end-is-no-length = The second end does not use a distance
# in set_number, passed to Err
features-lib-its-end-is-no-offset = The end does not use an offset
# in set_number, passed to Err
features-lib-its-second-end-is-no-offset = The second end does not use an offset
# in set_number, passed to Err: an extrude's start, bound to a variable, no longer an offset
features-lib-its-start-is-no-offset = The start does not use an offset
# in set_number, passed to Err
features-lib-it-has-no-draft = This feature does not have a draft
# in set_number, passed to Err
features-lib-it-has-no-wall = This feature does not have a thin wall
# in set_number, passed to Err
features-lib-it-turns-one-way-it-has = This revolve only goes in one direction, so it does not have a second angle
# in set_number, passed to Err
features-lib-a-revolve-of-value-is-no = The revolve angle must be more than 0°, but it is { $value }°
# in numbers.rs: a sheet metal size that follows a variable came to less than 0
features-lib-a-size-of-value-is-less = The size must be 0 or more, not { $value }. 0 uses the sheet's own value.
# in set_number, passed to map_err
features-lib-p-is-not-a-dimension = { $p } is not a dimension
# in set_number, passed to Err
features-lib-the-sketch-cannot-be-solved-with = The sketch cannot be solved with a dimension of { $value }{ $unit }
# in set_number, passed to Err
features-lib-an-argument-must-be-a-number = An argument must be a number
# in set_number, passed to Err
features-lib-a-pattern-can-make-at-most = A pattern can make at most { $assembly } components. Lower the count or copy fewer components.
# in set_number, passed to Err
features-lib-its-spacing-must-be-more-than = The spacing must be more than 0
# in set_number, passed to Err
features-lib-a-pattern-round-an-axis-has = A circular pattern does not have a spacing
# in set_number, passed to Err
features-lib-its-angle-must-be-more-than = The angle must be more than 0° and at most 360°
# in set_number, passed to Err
features-lib-a-pattern-along-a-direction-has = A linear pattern does not have an angle
# in set_number, passed to Err: a component pattern's second count or spacing set where it has no Direction 2
features-lib-a-pattern-of-one-direction-has = This pattern does not have a Direction 2
# in whole, passed to Err
features-lib-value-instances-is-no-count = The number of instances must be a whole number, not { $value }
# in base_bodies, passed to new
features-lib-something-it-uses-failed = something it uses failed
# in base_bodies, passed to new
features-lib-what-it-builds-on-did-not = A feature it uses could not be built
# in build_feature, passed to new
features-lib-suppressed-with-what-it-reads = suppressed because something it uses is suppressed
# in build_feature, passed to new
features-lib-what-it-is-on-or-takes = A feature it uses is suppressed
# in build_feature, passed to new
features-lib-its-sketch-did-not-build-message = The sketch could not be built: { $message }
# in build_feature, passed to new
features-lib-missing-geometry = missing geometry
# in build_feature, passed to new
features-lib-something-it-was-given-is-gone = A selected face or edge no longer exists.
# in source_of
features-lib-name-only-deletes-surfaces-delete-a = { $name } only deletes surfaces. Delete a piece of a solid to { $to ->
    [mirror] mirror
   *[pattern] pattern
} the cut.
# in source_of
features-lib-name-only-splits-the-body-delete = { $name } only splits the body. Delete a piece of it to { $to ->
    [mirror] mirror
   *[pattern] pattern
} the cut.
# in source_of
features-lib-name-takes-nothing-off-the-main = { $name } does not remove anything from the main body, so there is nothing to { $to ->
    [mirror] mirror
   *[pattern] pattern
}.
# in source_of, passed to new
features-lib-takes-nothing-away = nothing removed
# in curves_gone, passed to guides
features-lib-a-curve-edge-or-point-it = A selected curve, edge or point no longer exists.
# in curves_gone, passed to else
features-lib-a-curve-or-edge-it-was = A curve or edge it uses no longer exists.
# in uses_failed, passed to new
features-lib-a-sketch-it-uses-did-not = A sketch this feature uses could not be built. { UPPER_FIRST($message) }
# in profile, passed to new
features-lib-empty-sketch = empty sketch
# in profile, passed to new
features-lib-its-sketch-has-nothing-to-extrude = The sketch has nothing to extrude
# a surface's refusal of a sketch's regions picked
features-lib-a-surface-extrude-takes-the-whole = A surface extrude uses the whole sketch, not regions
# a surface's refusal of a sketch's regions picked
features-lib-a-surface-revolve-takes-the-whole = A surface revolve uses the whole sketch, not regions
# a surface's refusal of a sketch's regions picked
features-lib-a-surface-sweep-takes-the-whole = A surface sweep uses the whole sketch, not regions
# a surface's refusal of a sketch's regions picked
features-lib-a-surface-base-flange-takes-the = A surface base flange uses the whole sketch, not regions
