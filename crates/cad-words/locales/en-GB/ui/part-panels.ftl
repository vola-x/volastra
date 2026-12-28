### Text of crates/cad-ui/src/part_panels.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in rename_field, passed to why
ui-part-panels-rename = Rename
# in outliner, passed to heading
ui-part-panels-bodies = Bodies
# in outliner, passed to empty_note
ui-part-panels-no-bodies-yet = No bodies yet
# in with_face_rows
ui-part-panels-face-lost = Face lost
# in with_face_rows
ui-part-panels-face-i-of-label = Face { $i } of { $label }
# in with_face_rows
ui-part-panels-face-of-label = Face of { $label }
# in face_finish_row, passed to child
ui-part-panels-right-click-to-re-attach = right-click to Re-attach
# in face_finish_row, passed to row_toggle
ui-part-panels-remove-face-finish = Remove Face Finish
# in part_row
ui-part-panels-m-f-every-body-without-its = { $m } and { $f } are used for every body without its own material or finish
# in part_row
ui-part-panels-m-every-body-without-a-material = { $m } is used for every body without its own material
# in part_row
ui-part-panels-f-every-body-without-a-finish = { $f } is used for every body without its own finish
# in part_row
ui-part-panels-no-material-a-click-here-gives = No material. Click to give the part one.
# in part_row, passed to unwrap_or_else
ui-part-panels-no-material = no material
# in body_row, passed to else
ui-part-panels-kept-faces = { $kept ->
    [one] { $kept } face
   *[other] { $kept } faces
}
# in body_row, passed to pill
ui-part-panels-lost-lost = { $lost } lost
# in body_row
ui-part-panels-its-part-number-configuration-its-own = The body's part number. { $configuration }. You can type a different one in the Configuration table.
# in body_row, passed to source
ui-part-panels-from-the-parts-rule = From the part's rule.
# in body_row, passed to source
ui-part-panels-from-its-own-rule = From its own rule.
# in body_row, passed to source
ui-part-panels-typed-for-this-configuration = Set for this configuration.
# in body_row, passed to clash
ui-part-panels-tip-bodies-of-different-shapes-are = { $tip } Bodies with different shapes have this number.
# in body_marks, passed to change_dot
ui-part-panels-not-in-name-yet-update-keeps = Not saved in { $name } yet. Use Update to save it.
# in body_marks
ui-part-panels-raw = Raw
# in body_marks
ui-part-panels-what-a-click-picks-its-finish = { $what } · Click to choose its finish in { $name }
# in body_marks, passed to from_part
ui-part-panels-tip-the-material-is-the-parts = { $tip } · Uses the part's material
# in body_marks, passed to mass
ui-part-panels-mass-typed-kg = Mass typed: { $kg }
# in body_marks
ui-part-panels-made-by-tool = Made by { $tool }
# in body_eye, passed to hidden
ui-part-panels-show = Show
# in body_eye, passed to else
ui-part-panels-hide = Hide
# in apply_button, passed to child
ui-part-panels-done = Done
# in apply_button, passed to row_button
ui-part-panels-apply = Apply
# in apply_button, passed to row_button
ui-part-panels-click-bodies-to-apply-it-to = Select the bodies to apply it to
# in materials, passed to kind
ui-part-panels-material = Material
# in materials, passed to kind
ui-part-panels-finish = Finish
# in materials, passed to small_icon
ui-part-panels-new-noun = New { $noun }
# in materials, passed to child. $plural: materials or finishes, the message's choice
ui-part-panels-no-plural-match-query = No { $plural ->
    [materials] materials
   *[finishes] finishes
} match “{ $query }”
# in search_field, passed to child. $plural: materials or finishes, the message's choice
ui-part-panels-search-plural = Search { $plural ->
    [materials] materials
   *[finishes] finishes
}
# in fixed_look_row
ui-part-panels-take-the-material-off-a-body = Removes the material, so the body uses the part's material
# in fixed_look_row, passed to kind
ui-part-panels-take-the-finish-off-the-one = Removes the finish, so the next finish up is used
# in fixed_look_row, passed to kind
ui-part-panels-modelling-look = modelling look
# in fixed_look_row, passed to kind
ui-part-panels-the-material-shows = the material is shown
# in category_row
ui-part-panels-not-in-a-category = Not in a category
# in own_heading, passed to heading. $what: assembly or part, the message's choice
ui-part-panels-in-this-what = In this { $what ->
    [assembly] assembly
   *[part] part
}
# in materials: the heading over the materials an Import brought from another part
ui-part-panels-imported-materials = Imported materials
# in materials: the same over finishes
ui-part-panels-imported-finishes = Imported finishes
# in entry_row, passed to row_button
ui-part-panels-apply-to-what-is-selected = Apply to the selection
# in look_card. $what: assembly or part, the message's choice
ui-part-panels-changed-in-this-what-only-the = Changed in this { $what ->
    [assembly] assembly
   *[part] part
} only. The library is not changed.
# in look_card, passed to else. $what: assembly or part, the message's choice
ui-part-panels-only-in-this-what = Only in this { $what ->
    [assembly] assembly
   *[part] part
}
# in look_card: an entry an Import brought with another part's bodies
ui-part-panels-imported-from-another-part = Imported from another part
# in material_panel
ui-part-panels-revert-to-the-librarys = Revert to the Library's
# in material_panel
ui-part-panels-delete-name = Delete { $name }
# in material_panel, passed to child. $what: assembly or part, the message's choice
ui-part-panels-a-change-here-applies-only-to = A change here only affects this { $what ->
    [assembly] assembly
   *[part] part
}.
# in material_panel, passed to row
ui-part-panels-name = Name
# in material_panel
ui-part-panels-built-in = Built in
# in material_panel, passed to else
ui-part-panels-library = Library
# in material_panel, passed to picking
ui-part-panels-close-the-colour-picker = Close the colour picker
# in material_panel, passed to else
ui-part-panels-pick-a-colour = Choose a colour
# in material_panel, passed to row
ui-part-panels-colour = Colour
# in material_panel, passed to row
ui-part-panels-metal = Metal
# in material_panel, passed to row
ui-part-panels-surface = Surface
# in material_panel
ui-part-panels-polished = Polished
# in material_panel
ui-part-panels-matte = Matte
# in material_panel, passed to row
ui-part-panels-clarity = Clarity
# in material_panel
ui-part-panels-opaque = Opaque
# in material_panel
ui-part-panels-clear = Clear
# in material_panel, passed to row
ui-part-panels-clearcoat = Clearcoat
# in material_panel
ui-part-panels-none = None
# in material_panel
ui-part-panels-full = Full
# look_controls, a switch: the material is drawn with a wood's grain
ui-part-panels-wood-grain = Wood grain
# look_controls, under Wood grain: how the wood is made up, one of the three after it
ui-part-panels-made-of = Made of
ui-part-panels-one-piece = Solid
ui-part-panels-boards = Boards
ui-part-panels-plywood = Plywood
# look_controls, a slider: how far apart the wood's rings are, from Fine to Broad
ui-part-panels-rings = Rings
ui-part-panels-fine = Fine
ui-part-panels-broad = Broad
# look_controls, a slider: how much darker the dark part of each ring is, from Faint to Strong
ui-part-panels-contrast = Contrast
ui-part-panels-faint = Faint
ui-part-panels-strong = Strong
# look_controls, a slider: how much the grain wanders, from Straight to Wavy
ui-part-panels-grain = Grain
ui-part-panels-straight = Straight
ui-part-panels-wavy = Wavy
# look_controls, a slider: how much the wood's pores show, from None to Open
ui-part-panels-pores = Pores
ui-part-panels-open = Open
# look_controls, a slider under Boards: how wide each board is, from Narrow to Wide
ui-part-panels-board-width = Board width
ui-part-panels-narrow = Narrow
ui-part-panels-wide = Wide
# look_controls, a slider under Plywood: how thick each layer is, from Thin to Thick
ui-part-panels-layers = Layers
ui-part-panels-thin = Thin
ui-part-panels-thick = Thick
# in material_panel, passed to row
ui-part-panels-density = Density
# in switch_why: a selection filter switch's tooltip, what a Shift-click and the key (⇧1) do; a plain click takes its kind alone
ui-part-panels-shift-click-or-k-turns-it-on-or-off = Shift-click or press { $k } to turn it on or off
# in switch_why: the same with no key for it in the keymap
ui-part-panels-shift-click-turns-it-on-or-off = Shift-click to turn it on or off
# in switch_why, passed to map
ui-part-panels-k-every-kind = { $k }: every kind
# in free_select_pane, passed to why
ui-part-panels-groups = Groups
# in free_select_pane: the note on a kind's switch, greyed, where there is nothing of that kind to select (points while Intersection Curve waits, a tool box that uses no points)
ui-part-panels-none-to-select-here = None to select
# in free_select_pane, passed to view
ui-part-panels-sketches = Sketches
# in display_controls, passed to view
ui-part-panels-rendered-or-a-modelling-look = Switches between a rendered look and a modelling look
# in display_controls, passed to view
ui-part-panels-environment = Environment
# in display_controls, passed to toggle
ui-part-panels-render-materials = Render materials
# in display_controls, passed to toggle
ui-part-panels-reference-geometry-planes-sketches-axes-points = Shows planes, sketches, axes, points and curves
# in display_controls, passed to toggle
ui-part-panels-edges = Edges
# in display_controls, passed to toggle
ui-part-panels-perspective = Perspective
# in display_controls, passed to toggle
ui-part-panels-shadows = Shadows
# in display_controls, passed to toggle
ui-part-panels-ambient-occlusion = Ambient occlusion
# in display_controls, passed to toggle
ui-part-panels-ground-catches-the-shadows-and-occlusion = Shows a ground plane that catches shadows
# in looks_menu, passed to look_of
ui-part-panels-steel = Steel
# in looks_menu, passed to heading
ui-part-panels-rendered = Rendered
# in looks_menu, passed to item
ui-part-panels-materials = Materials
# in looks_menu, passed to heading
ui-part-panels-modelling = Modelling
# in environments_menu, passed to item
ui-part-panels-softbox-studio = Softbox Studio
# in entry_row, passed to child
ui-part-panels-edited = edited
# in body_marks, passed to push_str
ui-part-panels-centre-typed-on-join = Centre typed on { $join }
# in key_row: what the key beside it does, a word a key row shows
ui-part-panels-key-duplicate = duplicate
# in key_row: what the key beside it does, a word a key row shows
ui-part-panels-key-close = close
# in body_row: the name's tooltip of a body that is its own part and whose part number is its name; $source: from-the-parts-rule, from-its-own-rule or typed-for-this-configuration
ui-part-panels-its-own-part-its-part-number = This body is its own part, and its part number is its name. { $source }. You can type a different one in the Configuration table.
# in entry_row, at the row's end: the part has an older one than the library
ui-part-panels-older = older
# in material_panel: the density of a material's version before what is empty in it
ui-part-panels-solid-density = Solid density
# in material_panel: how many lines wide a print's walls are, and how wide a line is
ui-part-panels-walls = Walls
# in material_panel, under Walls: how thick they are together
ui-part-panels-wall-thickness = { $thickness } thick
# in material_panel: a print's solid layers under its top surfaces
ui-part-panels-top-layers = Top layers
# in material_panel: a print's solid layers over its bottom surfaces
ui-part-panels-bottom-layers = Bottom layers
# in material_panel: how high each layer of a print is
ui-part-panels-layer-height = Layer height
# in material_panel: the percentage of a print's inside that is plastic
ui-part-panels-infill = Infill
# in material_panel: the percentage of a body a lower density version fills
ui-part-panels-of-solid = Density
# in material_panel, after a percentage
ui-part-panels-percent-of-solid = % of solid
# look_panel: the heading over the organisation's materials or finishes, while its name is not known
ui-part-panels-organisation = Organisation
# entry_row: at the right of one of the app's own materials, still listed beside the library's of its name because this part uses it
ui-part-panels-in-use = in use
