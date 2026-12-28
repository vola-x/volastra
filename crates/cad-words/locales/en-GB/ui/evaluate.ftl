### Text of crates/cad-ui/src/evaluate.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in label, passed to self
ui-evaluate-minimum-distance = Minimum distance
# in label, passed to self
ui-evaluate-distance = Distance
# in label, passed to self
ui-evaluate-centre-distance = Centre distance
# in label, passed to self
ui-evaluate-maximum-distance = Maximum distance
# in tag, passed to self
ui-evaluate-centre = Centre
# in tag, passed to self
ui-evaluate-max = Max
# in readings, passed to reading
ui-evaluate-area = Area
# in readings, passed to reading
ui-evaluate-length = Length
# in readings, passed to reading
ui-evaluate-radius = Radius
# in readings, passed to reading
ui-evaluate-diameter = Diameter
# in readings, passed to reading
ui-evaluate-normal-distance = Normal distance
# in readings, passed to reading
ui-evaluate-angle = Angle
# in readings, passed to reading
ui-evaluate-total-length = Total length
# in readings, passed to reading
ui-evaluate-total-area = Total area
# in inertia_readings
ui-evaluate-py = Py
# in inertia_readings
ui-evaluate-pz = Pz
# in inertia_readings
ui-evaluate-lxx = Lxx
# in inertia_readings
ui-evaluate-lyy = Lyy
# in inertia_readings
ui-evaluate-lzz = Lzz
# in inertia_readings
ui-evaluate-lxy = Lxy
# in inertia_readings
ui-evaluate-lxz = Lxz
# in inertia_readings
ui-evaluate-lyz = Lyz
# in parse_mass, passed to Err
ui-evaluate-a-mass-is-more-than-nothing = The mass must be more than 0. Clear it to use the mass calculated from the material.
# in face_label, passed to element_label
ui-evaluate-face = Face
# in edge_label, passed to element_label
ui-evaluate-edge = Edge
# in element_label, passed to body
ui-evaluate-kind-of-b-axis = { $kind } of { $b }{ $axis }
# in element_label: a face or an edge of no body named, "Face (+Z)"
ui-evaluate-kind-axis = { $kind }{ $axis }
# in body_arg, passed to ok_or_else
ui-evaluate-which-body = No body was given
# in section_label, passed to handle
ui-evaluate-tilt-tilt = Tilt { $tilt }
# in section_label, passed to handle
ui-evaluate-turn-tilt = Turn { $tilt }
# in section_label, passed to handle
ui-evaluate-offset-offset = Offset { $offset }
# in hint
ui-evaluate-measure-drag-a-point-over-the = Measure: drag a point over the model · Click to start again · Esc closes
# in hint, passed to points
ui-evaluate-measure-click-the-second-point-on = Measure: click the second point on the model · Esc closes
# in hint, passed to points
ui-evaluate-measure-click-two-points-on-the = Measure: click two points on the model · Esc closes
# in hint, passed to Some
ui-evaluate-measure-click-faces-edges-or-vertices = Measure: select faces, edges or vertices · Esc closes
# in hint, passed to Some
ui-evaluate-measure-click-to-add-or-take = Measure: click to add or remove · Click empty space to clear · Esc closes
# in hint, passed to Some
ui-evaluate-mass-properties-esc-closes = Mass Properties · Esc closes
# in hint, an assembly's Mass Properties open
ui-evaluate-mass-properties-select-components = Mass Properties: select components to include only those · Esc closes
# in hint, passed to Some
ui-evaluate-part-performance-click-a-row-to = Part Performance: click a row to select it · Esc closes
# in hint, passed to Some
ui-evaluate-bend-data-click-a-bend-to = Bend Data: select a bend to see or change its rule · Esc closes
# in hint, passed to Some
ui-evaluate-sheet-checks-click-one-to-see = Sheet Checks: select a problem to see where it is · Esc closes
# in hint, passed to Some
ui-evaluate-section-view-click-a-plane-or = Section View: select a plane or a flat face to cut at · Drag the arrow to move the cut, or a ring to tilt it · Enter or right-click to keep it, Esc cancels
# in hint, passed to Some
ui-evaluate-draft-analysis-click-a-plane-a = Draft Analysis: select a plane, a flat face or a straight edge for the pull direction · Esc closes this and leaves the colours on
# in evaluate_command, passed to Err
ui-evaluate-which-way-elements-or-points = The mode must be elements or points
# in evaluate_command, passed to Err
ui-evaluate-open-measure-first = Open Measure first
# in evaluate_command, passed to Err
ui-evaluate-turn-draft-analysis-on-first = Turn Draft Analysis on first
# in evaluate_command, passed to Err
ui-evaluate-turn-section-view-on-first = Turn Section View on first
# in evaluate_command, passed to Err
ui-evaluate-which-axis-0-1-or-2 = The axis must be 0, 1 or 2
# in toggle_panel, passed to ok_or
ui-evaluate-open-a-part-first = Open a part first
# in toggle_panel, passed to Err
ui-evaluate-this-document-has-no-part = This document does not contain a part
# in draft_pull
ui-evaluate-draft-pulls-along-a-plane-a = Select a plane, a flat face or a straight edge for the pull direction
# in set_draft_angle, passed to Err
ui-evaluate-a-draft-angle-is-from-0 = The draft angle must be at least 0° and less than 90°
# in set_draft_angle, passed to ok_or
ui-evaluate-no-draft-analysis = No draft analysis
# in section_reference, passed to map_err
ui-evaluate-a-section-cuts-at-a-plane = Select a plane or a flat face to cut at
# in begin_body_field, passed to ok_or
ui-evaluate-that-body-is-gone = That body no longer exists
# in set_section_offset, passed to ok_or
ui-evaluate-no-section-view = No section view
# in measure_point, passed to Err
ui-evaluate-choose-point-to-point-in-measure = Choose Point to Point in Measure first
# in ask_geometry
ui-evaluate-no-part-is-open = no part is open
# in time_rebuild, passed to named
ui-evaluate-timing-the-rebuild = Timing the rebuild
# in line_rows, passed to TimeRow
ui-evaluate-line-line-code = Line { $line }: { $code }
# in assembly_section_ref, passed to Face
ui-evaluate-display-name-of-component = { $display_name } of { $component }
# in tag, passed to self
ui-evaluate-min = Min
# in inertia_readings
ui-evaluate-px = Px
# in set_body_print: a script's axis that is not one
ui-evaluate-the-print-direction-is = The print direction must be x, y or z
