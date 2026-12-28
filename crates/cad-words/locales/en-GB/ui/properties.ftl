### Text of crates/cad-ui/src/properties.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in render
ui-properties-edit-sketch-plane = Edit Sketch Plane
# in render
ui-properties-where-sketch-goes = New plane for { $sketch }
# in render
ui-properties-new-sketch = New Sketch
# in render, passed to tool
ui-properties-then-draw = Then { $draw }
# in render: what a new sketch waits for, where its tool is not a command
ui-properties-then-draw-in-it = Then draw in the sketch
# in render, passed to tool
ui-properties-choose-where-it-lives = Choose a plane for it
# in render, passed to heading
ui-properties-sketch-plane = Sketch plane
# in render, passed to child
ui-properties-flat-faces-of-a-body-work = You can also use a flat face, when the part has a body. Nothing opens until you select one.
# in render, passed to unwrap_or
ui-properties-its-plane = its plane
# in render
ui-properties-on-plane-what = On { $plane }{ $what }
# in render
ui-properties-turning-to-face-plane = Turning to face { $plane }
# in render, passed to map
ui-properties-k-in-a-tool-ends-it = Press { $k } in a tool to end it
# in render
ui-properties-curves = Curves
# in render, passed to key_does
ui-properties-undoes-the-last-step = undoes the last step
# in render, passed to key_does
ui-properties-hides-this = hides this
# in render
ui-properties-preview = Preview
# in render, passed to Some
ui-properties-shift-click-adds = Shift-click adds
# in render
ui-properties-click-adds-or-takes-out-esc = Click to add or remove · Esc closes Measure
# in render, passed to standard
ui-properties-reference-plane-axes = Reference plane · { $axes }
# in render, passed to standard
ui-properties-reference-plane = Reference plane
# in render, passed to key_does
ui-properties-clears-the-selection = clears the selection
# in render, passed to primary_button
ui-properties-sketch-on-label = Sketch on { $label }
# in render, passed to child
ui-properties-normal-to = Normal To
# in render, passed to heading
ui-properties-plane = Plane
# in render, passed to copy_row
ui-properties-normal = Normal
# in render, passed to copy_row
ui-properties-through = Through
# in render, passed to rolled
ui-properties-kind-rolled-back = { $kind } · rolled back
# in render
ui-properties-double-click-in-the-tree-also = You can also double-click it in the tree to edit it
# in render, passed to primary_button_with
ui-properties-edit-feature = Edit Feature
# in render, passed to rolled
ui-properties-roll-forward = Roll Forward
# in render, passed to else
ui-properties-roll-back = Roll Back
# in render
ui-properties-sketch-on-p = Sketch · on { $p }
# in render
ui-properties-sketch = Sketch
# in render
ui-properties-the-curves-hold-the-parts-curves = The Curves row contains the part's curves
# in render, passed to primary_button
ui-properties-edit-sketch = Edit Sketch
# in render
ui-properties-part-freeform-bodies = Part · Freeform · { $bodies ->
    [one] { $bodies } body
   *[other] { $bodies } bodies
}
# in render
ui-properties-each-tool-keeps-what-it-makes = Tools are not recorded in a timeline
# in render: under the model's name while its file downloads or is read
ui-properties-still-opening = Opening…
# in render
ui-properties-new-part-empty = New part · empty
# in render
ui-properties-part-sketches = Part · { $sketches ->
    [one] { $sketches } sketch
   *[other] { $sketches } sketches
}
# in render
ui-properties-part-features = Part · { $features ->
    [one] { $features } feature
   *[other] { $features } features
}
# in render
ui-properties-ready-to-sketch-no-setup-needed = Ready to sketch
# in render
ui-properties-select-a-sketch-and-press-k = Select a sketch and press { $k } to extrude it.
# in render
ui-properties-select-a-sketch-and-extrude-it = Select a sketch, then use Extrude.
# in render
ui-properties-start-with-a-sketch = Start with a sketch
# in render, passed to else
ui-properties-new-sketch-2 = New sketch
# in render
ui-properties-pick-a-plane-then-sketch-or = Select a plane, then use Sketch. You can also press { $k } first and then select the plane.
# in render
ui-properties-pick-a-plane-then-sketch-or-2 = Select a plane, then use Sketch, or use Sketch and then select the plane
# in element_panel, passed to primary_button_with
ui-properties-extrude = Extrude
# in element_panel, passed to heading
ui-properties-region = Region
# in element_panel, passed to copy_row
ui-properties-area = Area
# in element_panel, passed to copy_row
ui-properties-holes = Holes
# in element_panel, passed to ElementPanel
ui-properties-of-sketch = of { $sketch }
# in element_panel, passed to f
ui-properties-cylinder = Cylinder
# in element_panel, passed to f
ui-properties-cone = Cone
# in element_panel, passed to f
ui-properties-sphere = Sphere
# in element_panel, passed to f
ui-properties-torus = Torus
# in element_panel, passed to f
ui-properties-line = Line
# in element_panel, passed to f
ui-properties-arc = Arc
# in element_panel, passed to f
ui-properties-circle = Circle
# in element_panel, passed to f
ui-properties-ellipse = Ellipse
# in element_panel, passed to f
ui-properties-point = Point
# in element_panel, passed to f
ui-properties-freeform = Freeform
# in element_panel
ui-properties-of-label = of { $label }
# in element_panel
ui-properties-measuring = Measuring…
# in element_panel, passed to secondary_button
ui-properties-sketch-on-face = Sketch on Face
# in element_panel, passed to else
ui-properties-fillet-count-edges = { $count ->
    [1] Fillet
   *[other] Fillet { $count } edges
}
# in element_panel, passed to heading
ui-properties-geometry = Geometry
# in element_panel, passed to text_row
ui-properties-type = Type
# in element_panel, passed to copy_row
ui-properties-length = Length
# in element_panel, passed to copy_row
ui-properties-radius = Radius
# in element_panel
ui-properties-along = Along
# in element_panel
ui-properties-axis = Axis
# in element_panel, passed to form
ui-properties-position = Position
# in element_panel, passed to form
ui-properties-midpoint = Midpoint
# in element_panel, passed to form
ui-properties-centre = Centre
# in element_panel, passed to form
ui-properties-point-on-axis = Point on axis
# in element_panel, passed to form
ui-properties-centre-of-area = Centre of area
# in element_panel, passed to text_row
ui-properties-made-by = Made by
# in element_panel, passed to unwrap_or_else
ui-properties-none = None
# in element_panel, passed to then_some
ui-properties-the-parts = the part's
# in element_panel, passed to heading
ui-properties-looks = Looks
# in element_panel, passed to text_row
ui-properties-body = Body
# in element_panel, passed to text_row
ui-properties-material = Material
# in element_panel, passed to text_row
ui-properties-finish = Finish
# in element_panel, passed to unwrap_or
ui-properties-raw = Raw
# in element_panel, passed to heading
ui-properties-selection = Selection
# in element_panel, passed to copy_row
ui-properties-total-length = Total length
# in element_panel, passed to copy_row
ui-properties-total-area = Total area
# in body_panel, passed to name
ui-properties-n-not-in-the-library = { $n } (not in the library)
# in body_panel, passed to copy_row
ui-properties-density = Density
# in body_panel, passed to text_row
ui-properties-materials = Materials
# in body_panel, passed to heading
ui-properties-mass = Mass
# in body_panel, passed to copy_row
ui-properties-volume = Volume
# in body_panel, passed to copy_row
ui-properties-surface-area = Surface area
# in body_panel, passed to typed
ui-properties-mass-typed = Mass (typed)
# in body_panel, passed to text_row
ui-properties-no-material = No material
# in body_panel
ui-properties-centre-of-mass = Centre of mass
# in body_panel, passed to else
ui-properties-centre-of-volume = Centre of volume
# in body_panel, passed to copy_row
ui-properties-faces = Faces
# in body_panel, passed to secondary_button
ui-properties-mass-properties = Mass Properties
# in body_panel, passed to kind
ui-properties-solid-body = Solid body
# in body_panel, passed to kind
ui-properties-surface-body = Surface body
# in body_panel
ui-properties-solid-bodies = Solid bodies
# in body_panel
ui-properties-surface-bodies = Surface bodies
# in body_panel
ui-properties-s-solid-f-surface = { $s } solid, { $f } surface
# in render
ui-properties-freeform-what = Freeform{ $what }
# in render, passed to key_does
ui-properties-cancels = cancels
# in render, passed to key_does
ui-properties-exits = exits
# in render, passed to key_does
ui-properties-clears = clears

# The Selection panel where the document cannot be changed here (released,
# committed, or locked by someone else): its features and sketches are only
# looked at.
# the button on a feature selected
ui-properties-view-feature = View Feature
# the button on a sketch selected
ui-properties-view-sketch = View Sketch
# the button on an assembly's mate selected
ui-properties-view-mate = View Mate
# at the foot, a feature, a sketch or a mate selected
ui-properties-double-click-in-the-tree-shows = You can also double-click it in the tree to open it
# under the name of the feature open
ui-properties-only-looked-at = Viewing
# at the foot, a feature open: after the key that closes it
ui-properties-closes-it = closes it
