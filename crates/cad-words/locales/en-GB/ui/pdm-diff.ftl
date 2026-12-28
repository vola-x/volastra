### Text of crates/cad-ui/src/pdm_diff.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in from_json, passed to Err
ui-pdm-diff-features-json-is-format-format = features.json is format { $format }
# in from_json, passed to Err
ui-pdm-diff-features-json-is-format-2-a = This part was made in Freeform, so it does not have features to compare
# in placement_settings, passed to Setting
ui-pdm-diff-facing = Facing
ui-pdm-diff-profile = Profile
ui-pdm-diff-profiles = Profiles
ui-pdm-diff-pattern-of = Pattern of
ui-pdm-diff-features = Features
ui-pdm-diff-bodies = Bodies
ui-pdm-diff-main-body = Main body
ui-pdm-diff-operation = Operation
ui-pdm-diff-method = Method
ui-pdm-diff-references = References
ui-pdm-diff-positions = Positions
ui-pdm-diff-on = On
# A setting's name in a comparison: the plane or face a sketch is on
ui-pdm-diff-placed-on = On
ui-pdm-diff-sketch = Sketch
ui-pdm-diff-face = Face
ui-pdm-diff-points = Points
ui-pdm-diff-type = Type
ui-pdm-diff-size = Size
ui-pdm-diff-fit = Fit
ui-pdm-diff-end = End
ui-pdm-diff-depth = Depth
ui-pdm-diff-angle = Angle
ui-pdm-diff-second-angle = Second angle
ui-pdm-diff-radius = Radius
ui-pdm-diff-thickness = Thickness
ui-pdm-diff-value = Value
ui-pdm-diff-edges = Edges
ui-pdm-diff-guides = Guides
ui-pdm-diff-faces = Faces
ui-pdm-diff-direction-1 = Direction 1
ui-pdm-diff-direction = Direction
ui-pdm-diff-spacing = Spacing
ui-pdm-diff-instances = Instances
ui-pdm-diff-equal-spacing = Equal spacing
ui-pdm-diff-axis = Axis
ui-pdm-diff-mirror-plane = Mirror plane
ui-pdm-diff-neutral-plane = Neutral plane
ui-pdm-diff-path = Path
ui-pdm-diff-twist = Twist
ui-pdm-diff-tool = Tool
ui-pdm-diff-move = Move
ui-pdm-diff-translate = Translate
ui-pdm-diff-along = Along
ui-pdm-diff-distance = Distance
ui-pdm-diff-from = From
ui-pdm-diff-to = To
ui-pdm-diff-about = About
ui-pdm-diff-centre = Centre
ui-pdm-diff-copy = Copy
ui-pdm-diff-fill = Fill
ui-pdm-diff-contact = Contact
ui-pdm-diff-solved-by = Solved by
ui-pdm-diff-regions = Regions
ui-pdm-diff-skipped-instances = Skipped instances
ui-pdm-diff-make-solid = Make solid
ui-pdm-diff-surface-body = Surface body
ui-pdm-diff-outward = Outward
ui-pdm-diff-ruled = Ruled
ui-pdm-diff-closed = Closed
ui-pdm-diff-reverse-direction = Reverse direction
ui-pdm-diff-merge-result = Merge result
ui-pdm-diff-make = Make
ui-pdm-diff-hidden-bodies = Hidden bodies
ui-pdm-diff-sew = Sew
ui-pdm-diff-update-from-file = Update from file
# in settings, passed to regions
ui-pdm-diff-n-regions-of-sketch = { $n ->
    [one] { $n } region of { $sketch }
   *[other] { $n } regions of { $sketch }
}
# in settings, passed to else
ui-pdm-diff-off = Off
# in value
ui-pdm-diff-count-picked = { $count } selected
# in reference
ui-pdm-diff-one-of-of = { $one } of { $of }
# in list, passed to Some
ui-pdm-diff-a-face = a face
# in element_noun
ui-pdm-diff-an-edge = an edge
# in element_noun
ui-pdm-diff-a-vertex = a vertex
# in element_noun
ui-pdm-diff-a-point = a point
# in element_noun
ui-pdm-diff-a-curve = a curve
# in what, passed to push
ui-pdm-diff-renamed = Renamed
# in what, passed to push
ui-pdm-diff-moved-up = Moved up
# in what, passed to push
ui-pdm-diff-moved-down = Moved down
# in what, passed to suppressed
ui-pdm-diff-suppressed = Suppressed
# in what, passed to else
ui-pdm-diff-unsuppressed = Unsuppressed
# in what, passed to push
ui-pdm-diff-geometry = Geometry
# in what, passed to push
ui-pdm-diff-dimensions = Dimensions
# in what, passed to push
ui-pdm-diff-relations = Relations
# in pairs, passed to value
ui-pdm-diff-after-others = { $after } (others)
# in changed_alike (pdm_diff_assembly.rs): a component turned where it was; $position where it is
ui-pdm-diff-position-turned = { $position }, turned
# in changed_alike (pdm_diff_assembly.rs): a virtual part changed; $version says it is virtual
ui-pdm-diff-version-changed = { $version }, changed
# in dim_noun, passed to k
ui-pdm-diff-horizontal-distance = Horizontal distance
# in dim_noun, passed to k
ui-pdm-diff-vertical-distance = Vertical distance
# in dim_noun, passed to k
ui-pdm-diff-diameter = Diameter
# in manifest_pairs, passed to p
ui-pdm-diff-title = Title
# in manifest_pairs, passed to p
ui-pdm-diff-part-number = Part number
# in manifest_pairs, passed to p
ui-pdm-diff-mass = Mass
# in manifest_pairs, passed to p
ui-pdm-diff-uses = Uses

# A count in a comparison's row: faces picked. $n: how many, a number.
ui-pdm-diff-n-faces = { $n ->
    [one] { $n } face
   *[other] { $n } faces
}
# A count in a comparison's row: edges picked. $n: how many, a number.
ui-pdm-diff-n-edges = { $n ->
    [one] { $n } edge
   *[other] { $n } edges
}
# A count in a comparison's row: vertices picked. $n: how many, a number.
ui-pdm-diff-n-vertices = { $n ->
    [one] { $n } vertex
   *[other] { $n } vertices
}
# A count in a comparison's row: curves picked. $n: how many, a number.
ui-pdm-diff-n-curves = { $n ->
    [one] { $n } curve
   *[other] { $n } curves
}
# A count in a comparison's row: points picked. $n: how many, a number.
ui-pdm-diff-n-points = { $n ->
    [one] { $n } point
   *[other] { $n } points
}
# A count in a comparison's row: a pattern's positions. $n: how many, a number.
ui-pdm-diff-n-positions = { $n ->
    [one] { $n } position
   *[other] { $n } positions
}
# A count in a comparison's row: a pattern's instances skipped. $n: how many, a number.
ui-pdm-diff-n-instances = { $n ->
    [one] { $n } instance
   *[other] { $n } instances
}
# A count in a comparison's row: the items a version uses. $n: how many, a number.
ui-pdm-diff-n-items = { $n ->
    [one] { $n } item
   *[other] { $n } items
}
# in a feature's rows: a value's label and which of its parts changed ("Extrude1 · depth"). $label: the row's label; $key: the part's name
ui-pdm-diff-label-key = { $label } · { LOWER($key) }
