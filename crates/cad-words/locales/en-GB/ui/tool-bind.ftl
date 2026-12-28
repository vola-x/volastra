### Text of crates/cad-ui/src/tool_bind.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in place_word, passed to kind
ui-tool-bind-hole = Hole
# in place_word, passed to kind
ui-tool-bind-place = Place
# in instance_label, passed to two
ui-tool-bind-instance-i-j = Instance ({ $i }, { $j })
# in instance_label, passed to else
ui-tool-bind-instance-i = Instance { $i }
# in lose_region, passed to lost_because
ui-tool-bind-the-sketch-changed-and-this-region = The sketch changed and this region no longer exists. Change a dimension to bring it back, or select another region.
# in faces_gone, passed to lost_because
ui-tool-bind-an-earlier-feature-changed-and-the = This profile no longer exists, because an earlier feature changed. Select another profile to replace it, or remove it.
# in says_regions_gone
ui-tool-bind-sketches-changed-and-one-of-its = { $sketches } changed, and one of { $several ->
    [one] its
   *[other] their
} regions no longer exists. Change a dimension to bring it back, or select another region.
# in says_regions_gone
ui-tool-bind-sketches-changed-and-n-of-whose = { $sketches } changed, and { $n } of { $several ->
    [one] its
   *[other] their
} regions no longer exist. Change a dimension to bring them back, or select other regions.
# in put_on_from, passed to lost_because
ui-tool-bind-the-model-before-this-feature-changed = This edge no longer exists, because an earlier feature changed. It will be removed at the next rebuild.
ui-tool-bind-piece = Piece
# in cut_lost, passed to lost_because
ui-tool-bind-no-piece-there-now-the-bodies = This piece no longer exists, because the bodies it was cut from changed. Click × to remove it.
# in limited_to, passed to Some
ui-tool-bind-the-result-name-made-that-click = That was made by this { LOWER($result_name) }. Select a body that existed before it.
# in limited_to
ui-tool-bind-merges-into = merges into
# in limited_to: what a cutting tool does to solids
ui-tool-bind-cuts = cuts
# in limited_to, passed to Some
ui-tool-bind-label-is-a-surface-it-does = { $label } is a surface. This tool only { $does } solids.
# in thickens, passed to Some
ui-tool-bind-label-is-a-solid-thicken-takes = { $label } is a solid. Select surfaces to thicken.
# in row_name, passed to then
ui-tool-bind-name-its-open-edges = { $name }: its open edges
# in row_name
ui-tool-bind-piece-of-b = Piece of { $b }
# in row_name
ui-tool-bind-a-piece = A piece
# in note_of, passed to Some
ui-tool-bind-carries-on-along-n-tangent-edge = Continues along { $n } tangent { $n ->
    [one] edge
   *[other] edges
}
# in typed_words, passed to Count
ui-tool-bind-how-many = how many
# in typed_words
ui-tool-bind-a-radius-negative-chamfer = a radius (negative: chamfer)
# in typed_words
ui-tool-bind-xs-factor = X's factor
# in typed_words, passed to else
ui-tool-bind-a-factor = a factor
# in more_keys
ui-tool-bind-fillet-instead = Fillet instead
# in more_keys
ui-tool-bind-drag-out = Drag out / −
# in more_keys
ui-tool-bind-lean-the-first-face = Lean the first face
# in more_keys
ui-tool-bind-drag = Drag
# in more_keys
ui-tool-bind-inward-outward = Inward / Outward
# in more_keys
ui-tool-bind-chamfer-instead = Chamfer instead
# in more_keys
ui-tool-bind-drag-in = Drag in / −
# in more_keys
ui-tool-bind-side-1-side-2 = Side 1 / Side 2
# in more_keys
ui-tool-bind-either-way = Either way
# in more_keys
ui-tool-bind-how-far = How far
# in more_keys
ui-tool-bind-how-long = How long
# in more_keys, passed to type_at
ui-tool-bind-type-y = Type ΔY
# in more_keys, passed to type_at
ui-tool-bind-type-z = Type ΔZ
# in more_keys, passed to type_at
ui-tool-bind-type-x = Type ΔX
# in more_keys
ui-tool-bind-next-value = Next value
# in more_keys
ui-tool-bind-tab = Tab
# in more_keys
ui-tool-bind-type-the-distance = Type the distance
# in more_keys
ui-tool-bind-type-the-angle = Type the angle
# in option, passed to Err
ui-tool-bind-hole-is-simple-counterbore-countersink-or = hole is simple, counterbore, countersink or tapped
# in option, passed to Err
ui-tool-bind-fit-is-close-normal-or-loose = fit is close, normal or loose
# in option, passed to Err
ui-tool-bind-how-is-translate-along-point-to = how is translate, along, point_to_point or rotate
# in option, passed to Err
ui-tool-bind-about-is-x-y-z-or = about is x, y, z or axis
# in option, passed to Err
ui-tool-bind-orientation-is-plane-or-world = orientation is plane or world
# in option, passed to Err
ui-tool-bind-pivot-is-bbox-median-active-or = pivot is bbox, median, active or origin
# in option, passed to Err
ui-tool-bind-scale-about-is-bbox-median-active = scale_about is bbox, median, active, centroid, origin or point
# in option, passed to Err
ui-tool-bind-operation-is-add-subtract-or-common = operation is add, subtract or common
# in option, passed to Err
ui-tool-bind-w-is-no-way-to-place = { $w } is not a way to place a plane
# in section_note
ui-tool-bind-size-x-pitch-thread-cosmetic-not = { $size }x{ $pitch } thread, cosmetic only (not modelled)
# in note
ui-tool-bind-open-or-in-no-one-plane = These curves are not closed or not in one plane, so the result is a surface
# in note
ui-tool-bind-closes-a-volume-a-solid = Encloses a volume, so the result is a solid
# in note
ui-tool-bind-closes-a-volume-solid-makes-it = Encloses a volume · Choose Solid to make a solid
# in note
ui-tool-bind-open-open-edge-else-not-met = Not closed. { $open } { $open ->
    [one] edge does
   *[other] edges do
} not meet another surface, shown in red in the view.
# in profile_gone
ui-tool-bind-change-a-dimension-to-bring-the = This region no longer exists. Change a dimension to bring it back, select another region, or remove it.
# in profile_gone
ui-tool-bind-click-another-profile-to-replace-the = Select another profile to replace the missing one, or remove it
# in profile_gone
ui-tool-bind-click-other-profiles-to-replace-the = Select other profiles to replace the missing ones, or remove them
# in waits, passed to Some
ui-tool-bind-click-another-curve-or-tab-for = Select another curve, or Tab for the other direction
# in waits, passed to kind
ui-tool-bind-click-the-regions-to-revolve = Select the regions to revolve
# in waits, passed to kind
ui-tool-bind-click-the-regions-to-sweep = Select the regions to sweep
# in waits, passed to kind
ui-tool-bind-click-the-regions-to-extrude = Select the regions to extrude
# in waits, passed to Some
ui-tool-bind-holes-go-at-one-sketchs-points = Holes must all be at the points of one sketch or on one face. Remove the others.
# What a tool's main value is called where it is typed: "Extrude: drag the dot or type a depth". $word: the value's label in lower case; $vowel: yes where it starts with a vowel
ui-tool-bind-a-word = { $vowel ->
    [yes] an
   *[no] a
} { LOWER($word) }

# in idle: why a surface tool's tension buttons are greyed, in their tooltip: this end is in Contact
ui-tool-bind-set-this-end-to-tangent-or = Set this end to Tangent or Curvature to use tension
# in idle: this end is a sketch's curve, which has no face beside it to be tangent to
ui-tool-bind-tension-needs-the-edge-of-a = Tension only works at the edge of a face, set to Tangent or Curvature
# in idle: a boundary surface with curves in both directions
ui-tool-bind-tension-works-with-curves-in-one = Tension only works with curves in one direction
# in idle: a surface filling one closed loop of edges
ui-tool-bind-tension-works-between-separate-edges = Tension only works between separate edges
