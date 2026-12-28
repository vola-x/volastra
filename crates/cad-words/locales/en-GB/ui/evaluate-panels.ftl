### Text of crates/cad-ui/src/evaluate_panels.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in panel
ui-evaluate-panels-measure = Measure
# in panel
ui-evaluate-panels-mass-properties = Mass Properties
# in panel
ui-evaluate-panels-part-performance = Part Performance
# in panel
ui-evaluate-panels-bend-data = Bend Data
# in panel
ui-evaluate-panels-sheet-checks = Sheet Checks
# in panel
ui-evaluate-panels-interference-analysis = Interference Analysis
# in panel
ui-evaluate-panels-section-view = Section View
# in panel
ui-evaluate-panels-draft-analysis = Draft Analysis
# in close_button, passed to view
ui-evaluate-panels-close-esc = Close (Esc)
# in form_name, passed to f
ui-evaluate-panels-plane = Plane
# in form_name, passed to f
ui-evaluate-panels-cylinder = Cylinder
# in form_name, passed to f
ui-evaluate-panels-cone = Cone
# in form_name, passed to f
ui-evaluate-panels-sphere = Sphere
# in form_name, passed to f
ui-evaluate-panels-torus = Torus
# in form_name, passed to f
ui-evaluate-panels-line = Line
# in form_name, passed to f
ui-evaluate-panels-arc = Arc
# in form_name, passed to f
ui-evaluate-panels-circle = Circle
# in form_name, passed to f
ui-evaluate-panels-ellipse = Ellipse
# in form_name, passed to f
ui-evaluate-panels-point = Point
# in form_name, passed to f
ui-evaluate-panels-freeform = Freeform
# in measure, passed to new
ui-evaluate-panels-faces-and-edges = Faces and Edges
# in measure, passed to tip
ui-evaluate-panels-click-faces-edges-and-vertices-to = Select faces, edges and vertices to measure them
# in measure, passed to new
ui-evaluate-panels-point-to-point = Point to Point
# in measure, passed to tip
ui-evaluate-panels-click-two-points-anywhere-on-the = Click two points anywhere on the model, then drag either point to move it
# in measure_elements, passed to group
ui-evaluate-panels-picked-count = Selected  { $count }
# in measure_elements, passed to note
ui-evaluate-panels-click-faces-edges-or-vertices-to = Select faces, edges or vertices to measure
# in measure_elements, passed to note: what to pick while a Precise section shows its cut
ui-evaluate-panels-select-on-the-model-or-cut = Select faces, edges or vertices of the model or of the section's cut to measure them
# in measure_elements: a pick on a Precise section's cut, after its kind and form; $name is the body (a part) or the component (an assembly) it cuts
ui-evaluate-panels-cut-of = Cut of { $name }
# in measure_elements: a pick on a Precise section's cut whose body is not known
ui-evaluate-panels-section-cut = Section cut
# in measure_elements
ui-evaluate-panels-face = Face
# in measure_elements
ui-evaluate-panels-edge = Edge
# in measure_elements
ui-evaluate-panels-vertex = Vertex
# in measure_elements
ui-evaluate-panels-element = Element
# in measure_elements, passed to group
ui-evaluate-panels-measured = Measured
# in measure_elements, passed to note
ui-evaluate-panels-measuring = Measuring…
# in measure_points, passed to group
ui-evaluate-panels-points = Points
# in measure_points, passed to note
ui-evaluate-panels-click-two-points-on-the-model = Click two points on the model
# in measure_points, passed to copy_row
ui-evaluate-panels-point-1 = Point 1
# in measure_points, passed to note
ui-evaluate-panels-click-the-second-point = Click the second point
# in measure_points, passed to copy_row
ui-evaluate-panels-point-2 = Point 2
# in measure_points, passed to note
ui-evaluate-panels-drag-either-point-over-the-model = Drag either point over the model to move it
# in measure_points, passed to copy_row
ui-evaluate-panels-distance = Distance
# in performance, passed to figure
ui-evaluate-panels-rebuild = Rebuild
# in performance, passed to figure
ui-evaluate-panels-features = Features
# in performance, passed to figure
ui-evaluate-panels-triangles = Triangles
# in performance
ui-evaluate-panels-time-again = Time Again
# in performance
ui-evaluate-panels-rebuild-the-part-whole-again-timing = Rebuild the whole part again and time each feature
# in performance
ui-evaluate-panels-time-rebuild = Time Rebuild
# in performance
ui-evaluate-panels-rebuild-the-part-whole-timing-each = Rebuild the whole part and time each feature. The part is not changed.
# in performance, passed to then
ui-evaluate-panels-timing-the-rebuild = Timing the rebuild…
# in performance, passed to group
ui-evaluate-panels-rebuild-time = Rebuild time
# in performance
ui-evaluate-panels-rebuilding-the-part-each-feature-timed = Rebuilding the part and timing each feature…
# in performance
ui-evaluate-panels-each-lines-own-time-in-a = The time each line takes in a full rebuild
# in performance
ui-evaluate-panels-each-features-own-time-in-a = The time each feature takes in a full rebuild
# in performance
ui-evaluate-panels-how-long-each-feature-takes-to = Each feature's rebuild time
# in performance, passed to note
ui-evaluate-panels-the-part-has-changed-since-it = The part has changed since it was timed. Time it again to update the results.
# in performance, passed to note
ui-evaluate-panels-features-build-side-by-side-where = Some features are built at the same time, so their times add up to { $added }
# in performance, passed to group
ui-evaluate-panels-triangles-by-body = Triangles by body
# in performance, passed to note
ui-evaluate-panels-the-part-has-no-bodies-yet = The part does not have any bodies yet
# in assembly_performance, passed to figure
ui-evaluate-panels-components = Components
# in assembly_performance, passed to figure
ui-evaluate-panels-fast = Fast
# in assembly_performance, passed to group
ui-evaluate-panels-triangles-by-part = Triangles by part
# in assembly_performance, passed to note
ui-evaluate-panels-set-a-part-used-many-times = If a part is used many times, set Mesh Quality to Fast in its right-click menu
# in assembly_performance
ui-evaluate-panels-name-n-each-each = { $name } ×{ $n } · { $each } each
# in assembly_performance, passed to note
ui-evaluate-panels-nothing-shows-yet = Nothing is visible yet
# in show_all, passed to all
ui-evaluate-panels-show-fewer = Show Fewer
# in show_all, passed to else
ui-evaluate-panels-show-all-n = Show All { $n }
# in mass, passed to group
ui-evaluate-panels-part = Part
# in mass, an assembly's heading
ui-evaluate-panels-assembly = Assembly
# in mass, an assembly's heading while components are selected
ui-evaluate-panels-selected-n-of-of-components = Selected: { $n } of { $of } components
# in mass, an assembly none of whose bodies has a material
ui-evaluate-panels-no-component-has-a-material = The components do not have a mass. Apply a material to the bodies in their parts.
# in mass, components with a body without a material: $names lists them
ui-evaluate-panels-components-lack-a-material = { $count ->
    [one] { $names } has a body without a material. That body is not included in the mass.
   *[other] { $count } components have a body without a material. Those bodies are not included in the mass ({ $names }).
}
# in mass, hidden components: $names lists them
ui-evaluate-panels-includes-hidden-components = { $count ->
        [one] Includes { $names }, which is hidden
       *[other] Includes { $count } hidden components
    }
# in mass, the heading over an assembly's rows
ui-evaluate-panels-components-count = Components  { $count }
# in mass, passed to chosen
ui-evaluate-panels-selected-n-of-of-bodies = Selected: { $n } of { $of } bodies
# in mass, passed to copy_row
ui-evaluate-panels-mass = Mass
# in mass, passed to copy_row
ui-evaluate-panels-volume = Volume
# in mass, passed to copy_row
ui-evaluate-panels-surface-area = Surface area
# in mass
ui-evaluate-panels-centre-of-mass = Centre of mass
# in mass, passed to else
ui-evaluate-panels-centre-of-volume = Centre of volume
# in mass, passed to note
ui-evaluate-panels-no-body-has-a-material-so = No bodies have a material, so the mass is not known. Apply a material in the Materials panel.
# in mass, passed to note
ui-evaluate-panels-one-has-no-material-its-mass = { $one } does not have a material, so it is not included in the mass
# in mass, passed to note
ui-evaluate-panels-count-bodies-have-no-material-their = { $count } bodies do not have a material, so they are not included in the mass ({ $join })
# in mass, passed to note
ui-evaluate-panels-includes-one-which-is-hidden = Includes { $one }, which is hidden
# in mass, passed to note
ui-evaluate-panels-includes-count-hidden-bodies = Includes { $count } hidden bodies
# in mass, passed to note
ui-evaluate-panels-label-s-mass-is-typed-over = { $label }'s mass was typed in and replaces the calculated mass
# in mass, passed to note
ui-evaluate-panels-label-s-centre-of-mass-is = { $label }'s centre of mass was typed in
# in mass, passed to note
ui-evaluate-panels-typed-over-their-materials-join = These have a typed mass instead of a calculated one: { $join }
# in mass, passed to group
ui-evaluate-panels-bodies-count = Bodies  { $count }
# in body_rows
ui-evaluate-panels-surface = Surface
# in body_rows
ui-evaluate-panels-name-not-in-the-library = { $name } (not in the library)
# in body_rows
ui-evaluate-panels-no-material = No material
# in body_rows, passed to open
ui-evaluate-panels-hide-its-centre-of-mass = Hide its centre of mass
# in body_rows, passed to else
ui-evaluate-panels-show-its-centre-of-mass-to = Show the centre of mass, so you can change it
# in body_rows, passed to mass_typed
ui-evaluate-panels-typed-over-the-materials-clear-it = This replaces the mass calculated from the material. Clear it to go back.
# in body_rows, passed to else
ui-evaluate-panels-as-the-material-gives-it-type = Calculated from the material. Type a value to override it.
# in body_rows
ui-evaluate-panels-mass-typed = Mass typed
# in body_rows
ui-evaluate-panels-mass-and-centre-join-typed = Mass and centre of mass ({ $join }) typed in
# in body_rows
ui-evaluate-panels-centre-join-typed = Centre ({ $join }) typed
# in body_rows, passed to Some
ui-evaluate-panels-material-gives-kg = { $material } gives { $kg }
# in body_rows, passed to unwrap_or
ui-evaluate-panels-its-material = its material
# in body_rows, passed to Some
ui-evaluate-panels-a-surface-spread-evenly = a surface, spread evenly
# in body_rows, passed to Some
ui-evaluate-panels-no-material-2 = no material
# in body_rows, passed to else
ui-evaluate-panels-centre-of-mass-when-it-has = Centre of mass (needs a mass)
# in body_rows, passed to typed
ui-evaluate-panels-typed-over-the-computed-centre-clear = This replaces the calculated centre of mass. Clear it to go back.
# in body_rows, passed to else
ui-evaluate-panels-as-computed-type-where-it-is = Calculated from the shape. Type a value to override it on this axis.
# in inertia_group, passed to group
ui-evaluate-panels-inertia-at-the-centre-of-mass = Inertia at the centre of mass  { $suffix }
# in inertia_group, passed to child
ui-evaluate-panels-p-principal-l-along-x-y = P principal · L along X, Y, Z · Lxy = ∫xy dm
# in draft, passed to w
ui-evaluate-panels-front = Front
# in draft, passed to w
ui-evaluate-panels-top = Top
# in draft, passed to w
ui-evaluate-panels-right = Right
# in section_tool, a section's heading
ui-evaluate-panels-offset = Offset
# in section_tool, passed to action
ui-evaluate-panels-flip = Flip
# in section_tool, passed to action
ui-evaluate-panels-cut-away-the-other-side = Shows the other side of the cut
# in draft, passed to child
ui-evaluate-panels-stays-on-when-this-closes = This stays on when you close the panel
# in draft, passed to action
ui-evaluate-panels-turn-off = Turn Off
# in section_tool, a section's heading and passed to angle_row
ui-evaluate-panels-tilt = Tilt
# in section_tool, passed to angle_row
ui-evaluate-panels-turn = Turn
# in section_tool, passed to note
ui-evaluate-panels-or-drag-the-arrow-and-rings = Or drag the arrow and rings in the view
# in section_tool: the title while a saved section is edited
ui-evaluate-panels-section-view-name = Section View · { $name }
# in section_tool: the plane's pick box, empty
ui-evaluate-panels-select-a-plane-or-a-flat-face = Select a plane or a flat face
# in section_tool, a section's heading: Fast or Precise
ui-evaluate-panels-display = Display
# in section_tool: Fast's segment (the message above) and its tooltip
ui-evaluate-panels-the-view-cuts-the-model-at = Cuts the view of the model straight away and fills the cut with a flat colour
# in section_tool: Precise's segment and its tooltip
ui-evaluate-panels-precise = Precise
ui-evaluate-panels-each-solid-is-cut-its-cut = The engine cuts each solid. The cut faces show their material, and can be selected and measured.
# in section_keys: a row of the keys
ui-evaluate-panels-drag-the-arrow-or-a-ring = Drag the arrow or a ring
# in draft, passed to tip
ui-evaluate-panels-pull-square-to-the-display-name = Pull at right angles to the { $display_name }
# in draft, passed to group
ui-evaluate-panels-direction-of-pull = Direction of pull
# in draft, passed to value_row
ui-evaluate-panels-along = Along
# in draft, passed to value_row
ui-evaluate-panels-pulls-towards = Pulls towards
# in draft, passed to action
ui-evaluate-panels-reverse = Reverse
# in draft, passed to action
ui-evaluate-panels-pull-the-other-way = Pull the other way
# in draft, passed to note
ui-evaluate-panels-or-click-a-plane-a-flat = Or select a plane, a flat face or a straight edge
# in draft, passed to group
ui-evaluate-panels-draft-angle = Draft angle
# in draft, passed to group
ui-evaluate-panels-faces = Faces
# in draft, passed to key_row
ui-evaluate-panels-positive-draft = Positive draft
# in draft, passed to key_row
ui-evaluate-panels-along-the-pull-by-the-angle = Faces that point along the pull direction by this angle or more
# in draft, passed to key_row
ui-evaluate-panels-requires-draft = Requires draft
# in draft, passed to key_row
ui-evaluate-panels-within-the-angle-of-square-to = Faces that are at right angles to the pull direction, to within this angle
# in draft, passed to key_row
ui-evaluate-panels-negative-draft = Negative draft
# in draft, passed to key_row
ui-evaluate-panels-against-the-pull-by-the-angle = Faces that point against the pull direction by this angle or more
# in draft, passed to action
ui-evaluate-panels-the-part-in-its-look-again = Show the part's normal colours
# in sheet_checks, passed to note
ui-evaluate-panels-reading-the-sheet = Reading the sheet…
# in sheet_checks, passed to note
ui-evaluate-panels-no-body-here-is-sheet-metal = There are no sheet metal bodies here. Start with Base Flange.
# in sheet_checks, passed to map_or_else
ui-evaluate-panels-sheet = Sheet
# in sheet_checks, passed to count
ui-evaluate-panels-label-nothing-to-look-at = { $label }: nothing to check
# in sheet_checks, passed to count
ui-evaluate-panels-label-n-to-look-at = { $n ->
   *[other] { $label }: { $n } to check
}
# in sheet_checks, passed to note
ui-evaluate-panels-it-could-not-be-read-why = This could not be read: { $why }
# in sheet_checks, passed to group
ui-evaluate-panels-limits = Limits
# in table_choices
ui-evaluate-panels-where-its-figures-come-from-is = The source of the values is not known
# in table_choices, passed to list_label
ui-evaluate-panels-from-a-material = From a material
# in table_choices, passed to list_label
ui-evaluate-panels-my-tables = My tables
# in table_choices, passed to list_label
ui-evaluate-panels-org-s-tables = { $org }'s tables
# in table_choices, passed to note
ui-evaluate-panels-none-yet = None yet
# in table_choices, passed to table_choice
ui-evaluate-panels-revision-revision-source = Revision { $revision }. { $source }
# in table_choices, passed to list_label
ui-evaluate-panels-or = Or
# in table_choices, passed to table_choice
ui-evaluate-panels-new-table = New Table
# in table_choices, passed to table_choice
ui-evaluate-panels-type-its-figures-then-keep-it = Type the values, then save or share the table
# in table_copy, passed to table_button
ui-evaluate-panels-choose-a-table = Choose a Table…
# in table_copy, passed to table_button
ui-evaluate-panels-take-a-table-from-a-material = Use a table from a material, My Tables or your organisation
# in table_copy, passed to view
ui-evaluate-panels-click-to-say-where-its-figures = Click to add the source of these values
# in table_copy, passed to note
ui-evaluate-panels-source-not-said-click-to-say = The source is not known. Click to add the source of these values.
# in table_copy, passed to note
ui-evaluate-panels-source-said = Source: { $said }
# in table_copy, passed to note: a published table with a figure changed since; $said names
# the publication
ui-evaluate-panels-changed-by-hand-from = Values were changed by hand. Original source: { $said }
# in table_copy
ui-evaluate-panels-a-change-here-applies-only-to = A change here only affects this part
# in table_copy
ui-evaluate-panels-as-it-is-in-my-tables = Matches the table in My Tables
# in table_copy
ui-evaluate-panels-changed-from-my-tables = Changed from My Tables
# in table_copy
ui-evaluate-panels-no-longer-in-my-tables-this = This table is no longer in My Tables. This part still has its copy.
# in table_copy
ui-evaluate-panels-revision-revision-in-org-word = Revision { $revision } in { $org_word }
# in table_copy
ui-evaluate-panels-changed-from-revision-revision-in-org = Changed since revision { $revision } in { $org_word }
# in table_copy
ui-evaluate-panels-org-word-has-revision-latest-this = { $org_word } has revision { $latest }. This part uses revision { $revision }.
# in table_copy
ui-evaluate-panels-revision-revision-since-deleted-from-org = Revision { $revision } was deleted from { $org_word }. This part still has its copy.
# in table_copy
ui-evaluate-panels-revision-revision-from-imbrex-sign-in = Revision { $revision } from { -pdm }. Sign in to check for a newer one.
# in table_copy, passed to update
ui-evaluate-panels-save-to-my-tables = Save to My Tables
# in table_copy, passed to else
ui-evaluate-panels-add-to-my-tables = Add to My Tables
# in table_copy, passed to table_button
ui-evaluate-panels-keep-this-table-in-your-library = Save this table to your library to use it in other parts
# in table_copy, passed to then
ui-evaluate-panels-only-an-admin-of-org-changes = Only an admin of { $org } can change its bend tables
# in table_copy, passed to table_button
ui-evaluate-panels-take-revision-latest = Update to Revision { $latest }
# in table_copy, passed to table_button
ui-evaluate-panels-this-parts-flat-changes-to-the = Updates this part's flat pattern to use the newer values
# in table_copy, passed to table_button
ui-evaluate-panels-save-as-revision-revision = Save as Revision { $revision }
# in table_copy, passed to table_button
ui-evaluate-panels-everyone-in-org-sees-the-new = Everyone in { $org } will see the new revision. Parts that use it only change when you update them.
# in table_copy, passed to table_button
ui-evaluate-panels-share-in-org = Share in { $org }
# in table_copy, passed to table_button
ui-evaluate-panels-everyone-in-org-can-take-this = Everyone in { $org } can use this table. Parts that use it only change when you update them.
# in table_copy, passed to note
ui-evaluate-panels-between-rows-k-follows-lg-r = Between rows, K is interpolated along lg(r/t)
# in table_copy, passed to note
ui-evaluate-panels-one-row-this-k-at-any = This table has one row, so the same K-factor is used at any radius
# in table_copy, passed to label
ui-evaluate-panels-thickness = Thickness
# in table_copy, passed to else
ui-evaluate-panels-any = Any
# in table_copy, passed to table_button
ui-evaluate-panels-add-row = Add Row
# in table_copy, passed to table_button
ui-evaluate-panels-one-more-row-to-type-over = Add a row, then type its values
# in bends, passed to note
ui-evaluate-panels-reading-the-bends = Reading the bends…
# in bends, passed to group
ui-evaluate-panels-bends = Bends
# in bends, passed to group
ui-evaluate-panels-label-thickness-thick = { $label }: { $thickness } thick
# in bends, passed to tip
ui-evaluate-panels-one-k-factor-for-its-bends = Default K-factor for this body
# in bends, passed to new
ui-evaluate-panels-table = Table
# in bends, passed to tip
ui-evaluate-panels-k-by-thickness-and-bend-radius = Default K-factors for this body, from a table by thickness and bend radius
# in bends, passed to new
ui-evaluate-panels-allowance = Allowance
# in bends, passed to tip
ui-evaluate-panels-a-bend-allowance-typed-a-length = Default bend allowance for this body
# in bends, passed to new
ui-evaluate-panels-deduction = Deduction
# in bends, passed to tip
ui-evaluate-panels-a-bend-deduction-typed-a-length = Default bend deduction for this body
# in bends, passed to note
ui-evaluate-panels-its-bends-follow-words-changed-on = The bends use { $words }. Change this on the original Base Flange.
# in bends
ui-evaluate-panels-no-bends = No bends
# in bends
ui-evaluate-panels-n-bends = { $n ->
    [one] { $n } bend
   *[other] { $n } bends
}
# in bends
ui-evaluate-panels-angle = Angle
# in bends
ui-evaluate-panels-ba = BA
# in bends
ui-evaluate-panels-bd = BD
# in bends, passed to tip
ui-evaluate-panels-it-follows-what-the-sheets-bends = Uses the same rule as the rest of the sheet
# in bends, passed to tip
ui-evaluate-panels-a-k-factor-for-this-bend = A K-factor for this bend
# in bends, passed to tip
ui-evaluate-panels-a-bend-allowance-for-this-bend = A bend allowance for this bend, a length
# in bends, passed to tip
ui-evaluate-panels-a-bend-deduction-for-this-bend = A bend deduction for this bend, a length
# in body_rows: which of the part's axes a 3D printed body is printed along, over X, Y and Z
ui-evaluate-panels-print-direction = Print direction
# in body_rows, the tooltip of X, Y or Z beside Print direction
ui-evaluate-panels-layers-stack-along = Layers stack along { $axis }
