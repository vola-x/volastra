### Text of crates/cad-ui/src/drawing_panels.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in line_style_picker, passed to DdOption
ui-drawing-panels-inherit-role-name = Inherit ({ $role_name })
# in anchor_name
ui-drawing-panels-sketch-line-i = sketch line { $i }
# in anchor_name
ui-drawing-panels-sketch-point-i = sketch point { $i }
# in left_pane, passed to new
ui-drawing-panels-outliner = Outliner
# in left_pane, passed to new
ui-drawing-panels-models = Models
# in left_pane, passed to new
ui-drawing-panels-styles = Styles
# in left_pane, passed to new
ui-drawing-panels-variables = Variables
# in variables, passed to small_icon
ui-drawing-panels-new-variable = New Variable
# in variables, passed to child
ui-drawing-panels-named-values-for-any-text-on = Named values to use in any text on the drawing. Type {"{"}{"{"}name{"}"}{"}"} in a note, a dimension or a title block field.
# in variables, passed to small_icon
ui-drawing-panels-delete-variable = Delete Variable
# in variables, passed to child
ui-drawing-panels-uses-use-else = { $uses } { $uses ->
    [one] use
   *[other] uses
}
# in bom_rows, passed to link
ui-drawing-panels-parts-of-label = Parts of { $label }
# in bom_rows, passed to link
ui-drawing-panels-parts = Parts
# in bom_rows, passed to child
ui-drawing-panels-the-assembly-is-not-open-the = The assembly is not open. The table shows the list from the last time it was open.
# in bom_rows, passed to Some
ui-drawing-panels-description = Description
# in bom_rows, passed to label
ui-drawing-panels-expand-into-bodies = Expand into bodies
# in bom_rows: the heading over the columns a bill of materials can add
ui-drawing-panels-columns = Columns
# in bom_rows: the column of what one of each part weighs
ui-drawing-panels-mass-of-one = Mass of one
# in bom_rows: the field of how many rows a bill of materials has before it splits and goes on beside itself
ui-drawing-panels-split-after-rows = Split after (rows)
# in bom_rows: that field empty, the table in one piece however long
ui-drawing-panels-never-split = Never
# in bom_rows, passed to switch_row
ui-drawing-panels-number-n-bodies = { $number } · { $n } bodies
# in bom_rows, passed to child
ui-drawing-panels-only-the-parts-of-several-bodies = Lists only parts with several bodies that were inserted whole. The bodies of a split part have their own rows. This changes only this table, not the assembly.
# in assembly_view_rows, passed to label
ui-drawing-panels-hidden-components = Hidden components
# in assembly_view_rows, passed to small_button
ui-drawing-panels-show = Show
# in assembly_view_rows, passed to row
ui-drawing-panels-ghosts = Ghosts
# in section_part_rows, passed to label
ui-drawing-panels-components-cut = Components cut
# in section_part_rows, passed to child
ui-drawing-panels-none-the-section-crosses-no-component = The section does not cross any components
# in section_part_rows, passed to child
ui-drawing-panels-switch-one-off-to-leave-it = Turn off a component to leave it uncut, such as a fastener, shaft or pin
# in section_part_rows, passed to unwrap_or_else
ui-drawing-panels-inherit-view-hatch = Inherit ({ $view_hatch })
# in section_part_rows, passed to whole_above
ui-drawing-panels-whole-as-in-above = Not cut, as in { $above }
# in section_part_rows, passed to else
ui-drawing-panels-whole = Whole
# in view_sub, passed to kind
ui-drawing-panels-isometric = Isometric
# in view_sub, passed to map
ui-drawing-panels-from-trim-start-matches = from { $trim_start_matches }
# in view_sub, passed to kind
ui-drawing-panels-flat-pattern = Flat pattern
# in outliner_view_sub, after a view's name in the Outliner, for one set to one of its part's configurations: "Front · Large"
ui-drawing-panels-view-shows-configuration = { $shows } · { $configuration }
# in outliner, passed to view
ui-drawing-panels-filter-the-outliner = Filter the outliner
# in outliner, passed to PopItem
ui-drawing-panels-hide-children = Hide Children
# in outliner, passed to Some
ui-drawing-panels-show-in-outliner = Show in outliner
# in outliner, passed to small_button
ui-drawing-panels-new-sheet = New Sheet
# in outliner, passed to child
ui-drawing-panels-everything-is-filtered-out = Everything is filtered out
# in outliner, passed to Some
ui-drawing-panels-could-not-be-drawn = Could not be drawn
# in outliner, passed to else
ui-drawing-panels-hide = Hide
# in outliner, passed to own_locked
ui-drawing-panels-unlock = Unlock
# in outliner, passed to else
ui-drawing-panels-lock = Lock
# in outliner, passed to child
ui-drawing-panels-problems-text-else-could-not-be = { $problems } { $problems ->
    [one] text
   *[other] texts
} could not be filled in
# in outliner, passed to header_button
ui-drawing-panels-add-a-sheet-after-the-last = Add a sheet after the last
# in models
ui-drawing-panels-no-models-yet-add-a-part = There are no parts in this drawing yet. Add a part to draw it:
# in models, passed to else
ui-drawing-panels-add-a-part-to-draw-it = Add a part to draw:
# in models
ui-drawing-panels-missing-n = Missing: { $n }
# in models
ui-drawing-panels-missing-configuration = Missing configuration
# in models, passed to lost. $what: assembly or part, the message's choice
ui-drawing-panels-the-what-no-longer-has-the = The configuration these views used no longer exists in the { $what ->
    [assembly] assembly
   *[part] part
}, so they show the default. Click to choose another.
# in models, passed to else. $what: assembly or part, the message's choice
ui-drawing-panels-its-views-show-the-what-s = The views show the { $what ->
    [assembly] assembly
   *[part] part
}'s configuration { $name }. Click to choose another.
# in models, passed to status_icon
ui-drawing-panels-the-part-changed-its-views-are = The part has changed. Updating its views…
# in models, passed to child
ui-drawing-panels-add-view = Add View
# in models, passed to not_found
ui-drawing-panels-locate = Locate…
# in models, passed to else
ui-drawing-panels-open = Open
# in models, passed to not_found
ui-drawing-panels-the-parts-file-was-not-found = The part's file could not be found. Use Locate to show its views.
# in models, passed to else
ui-drawing-panels-the-part-is-not-open-open = The part is not open. Open it to show and update its views.
# in models, passed to header_button
ui-drawing-panels-add-model = Add Model
# in models
ui-drawing-panels-add-a-part-to-this-drawing = Add a part to this drawing from an open tab, a file or { -pdm }
# in models, passed to else
ui-drawing-panels-add-an-open-part-to-this = Add an open part to this drawing
# in styles
ui-drawing-panels-linework = Linework
# in styles
ui-drawing-panels-no-line-styles = No line styles
# in styles
ui-drawing-panels-hatching = Hatching
# in styles
ui-drawing-panels-no-hatch-styles = No hatch styles
# in styles
ui-drawing-panels-fonts = Fonts
# in styles
ui-drawing-panels-no-font-styles = No font styles
# in styles
ui-drawing-panels-dimensions = Dimensions
# in styles
ui-drawing-panels-no-dimension-styles = No dimension styles
# in styles, passed to small_icon
ui-drawing-panels-new-noun = New { $noun }
# in styles, passed to small_icon
ui-drawing-panels-new-folder = New folder
# in styles, passed to StyleRow
ui-drawing-panels-inherit = Inherit
# in styles, passed to row_button
ui-drawing-panels-apply = Apply
# in styles, passed to row_button
ui-drawing-panels-clear-the-style-from-the-selection = Clear the style from the selection
# in styles, passed to row_button
ui-drawing-panels-apply-to-the-selection = Apply to the selection
# in styles, passed to small_icon
ui-drawing-panels-delete-folder-its-styles-stay = Delete the folder. Its styles are kept.
# in tab_items
ui-drawing-panels-field = Field
# in tab_items, passed to b
ui-drawing-panels-note = Note
# in tab_items, passed to b
ui-drawing-panels-picture = Picture
# in tab_items, passed to b
ui-drawing-panels-projection-symbol = Projection Symbol
# in tab_items, passed to b
ui-drawing-panels-sheet-properties = Sheet Properties
# in tab_items, passed to b
ui-drawing-panels-template-properties = Template Properties
# in tab_items, passed to b
ui-drawing-panels-drawing-properties = Drawing Properties
# in tab_items
ui-drawing-panels-zoom-to-fit = Zoom to Fit
# in tab_items
ui-drawing-panels-model-view = Model View
# in tab_items, passed to b
ui-drawing-panels-3-views = 3 Views
# in tab_items, passed to b
ui-drawing-panels-projected = Projected
# in tab_items, passed to b
ui-drawing-panels-section = Section
# in tab_items, passed to b
ui-drawing-panels-detail = Detail
# in tab_items, passed to b
ui-drawing-panels-flat-pattern-2 = Flat Pattern
# in tab_items, passed to b
ui-drawing-panels-break = Break
# in tab_items
ui-drawing-panels-automode-dimension = Automode Dimension
# in tab_items, passed to b
ui-drawing-panels-radius = Radius
# in tab_items, passed to b
ui-drawing-panels-diameter = Diameter
# in tab_items, passed to b
ui-drawing-panels-angle = Angle
# in tab_items, passed to b
ui-drawing-panels-centre-mark = Centre Mark
ui-drawing-panels-hole-callout = Hole Callout
# in tab_items, passed to b
ui-drawing-panels-centreline = Centreline
# in tab_items, passed to b
ui-drawing-panels-intersection = Intersection
# in tab_items, passed to b
ui-drawing-panels-balloon = Balloon
# the Annotate tab's button
ui-drawing-panels-auto-balloon = Auto Balloon
# in tab_items, passed to b
ui-drawing-panels-bill-of-materials = Bill of Materials
# in tab_items, passed to b
ui-drawing-panels-bend-table = Bend Table
# in tab_items, passed to b
ui-drawing-panels-sheet-template = Sheet Template
# in tab_items, passed to b
ui-drawing-panels-export = Export
# in tab_items, passed to b
ui-drawing-panels-print = Print
# in tab_items, passed to b
ui-drawing-panels-print-sheet = Print Sheet
# in tab_items, passed to b
ui-drawing-panels-hidden-lines = Hidden Lines
# in tab_items, passed to b
ui-drawing-panels-tangent-edges = Tangent Edges
# in bar_actions, passed to Some
ui-drawing-panels-esc = Esc
ui-drawing-panels-add-a-flat-pattern-view-first = Add a Flat Pattern view first. The bend table lists its bends.
ui-drawing-panels-this-sheet-has-views-already-standard = This sheet already has views. Standard 3 View needs an empty sheet.
ui-drawing-panels-annotate = Annotate
ui-drawing-panels-sheet = Sheet
ui-drawing-panels-view = View
ui-drawing-panels-views = Views
# in canvas_overlays
ui-drawing-panels-name-was-not-found = { $name } was not found
# in canvas_overlays
ui-drawing-panels-name-is-closed = { $name } is closed
# in canvas_overlays, passed to child
ui-drawing-panels-its-views-stop-updating-and-dimensions = The views will stop updating, and dimensions cannot be added until it is found
# in canvas_overlays, passed to child
ui-drawing-panels-n-annotation-else-lost-their-model = { $n } { $n ->
    [one] annotation has
   *[other] annotations have
} lost { $n ->
    [one] its
   *[other] their
} model geometry
# in canvas_overlays: what the annotations are on, only hidden in the
# display state their view shows
ui-drawing-panels-n-annotations-on-hidden = { $n ->
    [one] { $n } annotation points to something hidden by its view's display state
   *[other] { $n } annotations point to something hidden by their view's display state
}
# in canvas_overlays, passed to show_lost
ui-drawing-panels-hide-them = Hide them
# in canvas_overlays, passed to else
ui-drawing-panels-show-them = Show them
# in key_row, passed to Some
ui-drawing-panels-tab = Tab
# in panel, passed to panel_shell
ui-drawing-panels-sketch = Sketch
# in model_panel, passed to panel_shell
ui-drawing-panels-views-view-else-else2 = { $views } { $views ->
    [one] view
   *[other] views
}{ $missing ->
    [yes] {" "}· not open
   *[no] {""}
}
# in model_panel, passed to label
ui-drawing-panels-properties = Properties
# in model_panel
ui-drawing-panels-part-number = Part number
# in model_panel
ui-drawing-panels-material = Material
# in model_panel
ui-drawing-panels-mass = Mass
# in model_panel, passed to child
ui-drawing-panels-any-text-can-use-these-faint = You can use these in any text: {"{"}{"{"}part_number{"}"}{"}"}, {"{"}{"{"}material{"}"}{"}"}, {"{"}{"{"}mass{"}"}{"}"}, {"{"}{"{"}description{"}"}{"}"}, {"{"}{"{"}title{"}"}{"}"}. Values from the part are shown in grey. Type a value to replace one.
# in tool_panel
ui-drawing-panels-re-attach-text = Re-attach { $text }
# in tool_panel, passed to chip_row_flags
ui-drawing-panels-model = Model
# in tool_panel
ui-drawing-panels-next-orientation = next orientation
# in tool_panel, passed to row
ui-drawing-panels-keeps = Unchanged
# in tool_panel, passed to row
ui-drawing-panels-its-place-style-and-text = its position, style and text
# in tool_panel
ui-drawing-panels-next-candidate = next candidate
# in tool_panel
ui-drawing-panels-leave-lost = leave lost
# in tool_panel, passed to chip_row
ui-drawing-panels-alignment = Alignment
# in tool_panel
ui-drawing-panels-aligned = Aligned
# in tool_panel
ui-drawing-panels-free = Free
# in tool_panel
ui-drawing-panels-aligned-free = aligned / free
# in tool_panel
ui-drawing-panels-flip-viewing-side = flip viewing side
# in tool_panel, passed to row
ui-drawing-panels-scale = Scale
# in tool_panel, passed to child
ui-drawing-panels-2-the-source-view = 2× the source view
# in tool_panel, passed to chip_row
ui-drawing-panels-measure-as = Measure as
# in tool_panel
ui-drawing-panels-automode = Automode
# in tool_panel
ui-drawing-panels-horizontal = Horizontal
# in tool_panel
ui-drawing-panels-vertical = Vertical
# in tool_panel, passed to align
ui-drawing-panels-text-parallel = Text parallel
# in tool_panel, passed to align
ui-drawing-panels-text-perpendicular = Text perpendicular
# in tool_panel, passed to align
ui-drawing-panels-text-horizontal = Text horizontal
# in tool_panel, passed to place
ui-drawing-panels-text-inline = Text inline
# in tool_panel, passed to place
ui-drawing-panels-text-offset = Text offset
# in tool_panel, passed to arrows_out
ui-drawing-panels-arrows-outside = Arrows outside
# in tool_panel, passed to else
ui-drawing-panels-arrows-inside = Arrows inside
# in tool_panel, passed to diameter
ui-drawing-panels-circles = Circles: Ø
# in tool_panel, passed to else
ui-drawing-panels-circles-r = Circles: R
# in tool_panel, passed to label
ui-drawing-panels-options = Options
# in tool_panel
ui-drawing-panels-inline-offset = inline / offset
# in tool_panel
ui-drawing-panels-r = Ø / R
# in tool_panel
ui-drawing-panels-far-side = far side
# in tool_panel
ui-drawing-panels-in-the-view-on-the-sheet = in the view / on the sheet
# in part_choices, passed to nothing_open
ui-drawing-panels-nothing-open-to-draw-open-a = There is no open part or assembly to draw. Open one, or browse for a file.
# in part_choices, passed to action_row
ui-drawing-panels-from-a-file = From a file…
# in part_choices
ui-drawing-panels-from-imbrex = From { -pdm }…
# in selection_panel
ui-drawing-panels-n-more = {" "}(+{ $n } more)
# in selection_panel, passed to panel_shell
ui-drawing-panels-view-of-model = View of { $model }
# in selection_panel, passed to panel_shell, for a view set to one of its part's configurations
ui-drawing-panels-view-of-model-configuration = View of { $model } › { $configuration }
# in selection_panel, passed to row
ui-drawing-panels-orientation = Orientation
# in selection_panel
ui-drawing-panels-parent = Parent
# in selection_panel, passed to row
ui-drawing-panels-turn = Turn
# in selection_panel, passed to row
ui-drawing-panels-lays-flat = Lays flat
# in selection_panel, passed to row
ui-drawing-panels-hidden-lines-2 = Hidden lines
# in selection_panel
ui-drawing-panels-removed = Removed
# in selection_panel
ui-drawing-panels-shown = Shown
# in selection_panel
ui-drawing-panels-wireframe = Wireframe
# in selection_panel, passed to row
ui-drawing-panels-tangent-edges-2 = Tangent edges
# in selection_panel
ui-drawing-panels-styled = Styled
# in selection_panel
ui-drawing-panels-as-visible = As visible
# in selection_panel, passed to row
ui-drawing-panels-aligned-with = Aligned with
# in selection_panel, passed to row
ui-drawing-panels-cut-from = Cut from
# in selection_panel, passed to small_button
ui-drawing-panels-flip = Flip
# in selection_panel, passed to row
ui-drawing-panels-enlarges = Enlarges
# in selection_panel, passed to row
ui-drawing-panels-letter = Letter
# in selection_panel, passed to row
ui-drawing-panels-label = Label
# in selection_panel, passed to row
ui-drawing-panels-position = Position
# in selection_panel, passed to row
ui-drawing-panels-locked = Locked
# in selection_panel
ui-drawing-panels-show-component = show component
# in selection_panel
ui-drawing-panels-hide-component = hide component
# in selection_panel, passed to else
ui-drawing-panels-hidden-lines-3 = hidden lines
# in selection_panel, passed to child
ui-drawing-panels-its-component-is-gone-from-the = This component is no longer in the assembly. Its last position is shown.
# a dimension's, note's or balloon's panel: the display state its view shows
# hides the part it is on
ui-drawing-panels-what-it-is-on-is-hidden = This points to something hidden by the view's display state. Delete it, or choose another display state for the view.
# in selection_panel, passed to child
ui-drawing-panels-what-it-measured-is-gone-from = The geometry this measured is no longer in the model. Its last position is shown.
# the same card for a symbol, a note or a balloon, which measure nothing
ui-drawing-panels-what-it-pointed-to-is-gone = The geometry this pointed to is no longer in the model. Its last position is shown.
# in selection_panel, passed to unwrap_or_else
ui-drawing-panels-component-gone = { $component } (deleted)
# in selection_panel, passed to row
ui-drawing-panels-component = Component
# in selection_panel, passed to unwrap_or_else
ui-drawing-panels-a-view-since-deleted = A view since deleted
# in selection_panel, passed to row
ui-drawing-panels-lists = Lists
# in selection_panel
ui-drawing-panels-centre-of-element = centre of { $element }
# in selection_panel
ui-drawing-panels-outline-of-element = outline of { $element }
# in selection_panel, passed to at. $k: right, top, left or bottom, the message's choice
ui-drawing-panels-k-point-of-element = { $k ->
    [right] rightmost
    [top] top
    [left] leftmost
   *[bottom] bottom
} point of { $element }
# in selection_panel
ui-drawing-panels-start-of-element = start of { $element }
# in selection_panel
ui-drawing-panels-end-of-element = end of { $element }
# in selection_panel
ui-drawing-panels-measures = Measures
# in selection_panel
ui-drawing-panels-the-models-not-shown = from the model, not shown
# in selection_panel, passed to else
ui-drawing-panels-from-the-model = from the model
# in selection_panel, passed to row
ui-drawing-panels-value = Value
# in selection_panel, passed to child
ui-drawing-panels-count-more-lines = { $count } more lines
# in selection_panel, passed to row
ui-drawing-panels-text = Text
# in selection_panel, passed to row
ui-drawing-panels-font = Font
# in selection_panel, passed to row
ui-drawing-panels-size = Size
# in selection_panel, passed to Some
ui-drawing-panels-inherit-inherited = Inherit ({ $inherited })
# in selection_panel, passed to row
ui-drawing-panels-align = Align
# in selection_panel
ui-drawing-panels-left = Left
# in selection_panel
ui-drawing-panels-centre = Centre
# in selection_panel
ui-drawing-panels-right = Right
# in selection_panel
ui-drawing-panels-auto-facing-the-tip = Auto (facing the tip)
# in selection_panel
ui-drawing-panels-top-left = ↖ Top left
# in selection_panel
ui-drawing-panels-top-right = ↗ Top right
# in selection_panel
ui-drawing-panels-bottom-left = ↙ Bottom left
# in selection_panel
ui-drawing-panels-bottom-right = ↘ Bottom right
# in selection_panel, passed to row
ui-drawing-panels-leader = Leader
# in selection_panel, passed to else
ui-drawing-panels-leaders = { $n ->
    [one] { $n } leader
   *[other] Leaders
}
# in selection_panel, passed to small_button
ui-drawing-panels-add = Add
# in selection_panel, passed to small_button
ui-drawing-panels-remove-last = Remove last
# in selection_panel, passed to row
ui-drawing-panels-border = Border
# in selection_panel, passed to row
ui-drawing-panels-line-style = Line style
# in selection_panel, passed to row
ui-drawing-panels-where = Where
# in selection_panel, passed to capitalised
ui-drawing-panels-element-and-placement-meet-carried-on = { $element } and { $placement } meet when extended
# in selection_panel, passed to row
ui-drawing-panels-belongs-to = Belongs to
# in selection_panel, passed to in_view
ui-drawing-panels-move-to-sheet = Move to sheet
# in selection_panel, passed to else
ui-drawing-panels-move-into-view = Move into view
# in selection_panel, passed to row
ui-drawing-panels-name = Name
# in selection_panel, passed to row
ui-drawing-panels-number = Number
# in selection_panel, passed to dropdown
ui-drawing-panels-i-of-count = { $i } of { $count }
# in selection_panel, passed to row
ui-drawing-panels-custom = Custom
# in selection_panel, passed to Some
ui-drawing-panels-width-height-in-suffix = width × height in { $suffix }
# in selection_panel, passed to shown
ui-drawing-panels-landscape = Landscape
# in selection_panel, passed to shown
ui-drawing-panels-portrait = Portrait
# in selection_panel, passed to child. $title: the template's title; $label: the paper's name; $shown: landscape or portrait, the message's choice
ui-drawing-panels-title-draws-label-shown-only = { $title } only supports { $label } in { $shown ->
    [landscape] landscape
   *[portrait] portrait
}
# in selection_panel, passed to Some
ui-drawing-panels-views-at-the-sheets-scale-follow = views that use the sheet's scale also change
# in selection_panel, passed to label
ui-drawing-panels-title-block = Title block
# in selection_panel, passed to child
ui-drawing-panels-the-values-are-this-drawings-the = The values belong to this drawing. The cells and labels come from { $title }. To change those, use Template ⋯ › Open Template.
# in selection_panel
ui-drawing-panels-previous-sheet = previous sheet
# in selection_panel
ui-drawing-panels-next-sheet = next sheet
# in problem_row, passed to child
ui-drawing-panels-its-text-problem = Text: { $problem }
# in style_panel, passed to then
ui-drawing-panels-inherit-shown = Inherit ({ $shown })
# in style_panel, passed to DdOption
ui-drawing-panels-inherit-the-standard = Inherit (the standard)
# in style_panel
ui-drawing-panels-hatch-style = Hatch style
# in style_panel
ui-drawing-panels-font-style = Font style
# in style_panel
ui-drawing-panels-dimension-style = Dimension style
# in style_panel, passed to small_icon
ui-drawing-panels-delete-style-what-uses-it-inherits = Delete the style. Anything that uses it will use the parent style.
# in style_panel, passed to child
ui-drawing-panels-the-standards = the standard's
# in style_panel, passed to row
ui-drawing-panels-based-on = Based on
# in style_panel, passed to row
ui-drawing-panels-width = Width
# in style_panel, passed to row
ui-drawing-panels-type = Type
# in style_panel
ui-drawing-panels-the-themes = The theme's
# in style_panel, passed to row
ui-drawing-panels-colour = Colour
# in style_panel, passed to row
ui-drawing-panels-dash-scale = Dash scale
# in style_panel, passed to row
ui-drawing-panels-dxf-layer = DXF layer
# in style_panel, passed to row
ui-drawing-panels-used-by = Used by
# in style_panel, passed to row
ui-drawing-panels-pattern = Pattern
# in style_panel, passed to row
ui-drawing-panels-spacing = Spacing
# in style_panel, passed to row
ui-drawing-panels-line = Line
# in style_panel, passed to row
ui-drawing-panels-next-part = Next part
# in style_panel, passed to Some
ui-drawing-panels-how-the-next-part-of-an = the angle added for the next part in an assembly section
# in style_panel, passed to unwrap_or_else
ui-drawing-panels-any = Any
# in style_panel, passed to row
ui-drawing-panels-family = Family
# in style_panel, passed to row
ui-drawing-panels-height = Height
# in style_panel, passed to Some
ui-drawing-panels-capital-height-iso-3098-h = capital height (ISO 3098 h)
# in style_panel, passed to row
ui-drawing-panels-case = Case
# in style_panel
ui-drawing-panels-as-typed = As typed
# in style_panel
ui-drawing-panels-upper = UPPER
# in style_panel, passed to row
ui-drawing-panels-embed-in-pdf = Embed in PDF
# in style_panel, passed to Upper
ui-drawing-panels-20-thru-0-1-45 = Ø20 THRU ±0.1 · 45°
# in style_panel, passed to else
ui-drawing-panels-20-thru-0-1-45-2 = Ø20 thru ±0.1 · 45°
# in style_panel, passed to row
ui-drawing-panels-text-height = Text height
# in style_panel, passed to row
ui-drawing-panels-arrows = Arrows
# in style_panel, passed to row
ui-drawing-panels-arrow-length = Arrow length
# in style_panel, passed to row
ui-drawing-panels-gap = Gap
# in style_panel, passed to Some
ui-drawing-panels-between-the-object-and-an-extension = between the object and an extension line
# in style_panel, passed to row
ui-drawing-panels-overshoot = Overshoot
# in style_panel, passed to row
ui-drawing-panels-precision = Precision
# in style_panel, passed to then
ui-drawing-panels-the-drawings-precision = the drawing's Precision
# in style_panel, passed to row
ui-drawing-panels-trailing-zeros = Trailing zeros
# in style_panel
ui-drawing-panels-off = Off
# in style_panel, passed to row
ui-drawing-panels-default = Default
# in role_users, passed to name
ui-drawing-panels-visible-edges-in-every-view = Visible edges, in every view
# in role_users, passed to name
ui-drawing-panels-hidden-edges-where-views-show-them = Hidden edges, in views that show them
# in role_users, passed to name
ui-drawing-panels-tangent-edges-hatching = Tangent edges, hatching
# in role_users, passed to name
ui-drawing-panels-centre-marks-and-centrelines = Centre marks and centrelines
# in role_users, passed to name
ui-drawing-panels-section-cut-lines = Section cut lines
# in role_users, passed to name
ui-drawing-panels-sketch-geometry = Sketch geometry
# in role_users, passed to name
ui-drawing-panels-dimensions-leaders-notes = Dimensions, leaders, notes
# in role_users, passed to name
ui-drawing-panels-the-sheets-border-and-title-block = The sheet's border and title block
# in role_users, passed to name
ui-drawing-panels-flat-patterns-bend-lines-folding-up = Bend lines for bends that fold up, in flat patterns
# in role_users, passed to name
ui-drawing-panels-flat-patterns-bend-lines-folding-down = Bend lines for bends that fold down, in flat patterns
# in role_users, passed to name
ui-drawing-panels-nothing-yet = Nothing yet
# in save_as_button, passed to child
ui-drawing-panels-save-as = Save As…
# in dialog_view, passed to secondary_button
ui-drawing-panels-close = Close
# in dialog_view, passed to row
ui-drawing-panels-standard = Standard
# in dialog_view
ui-drawing-panels-iso = ISO
# in dialog_view
ui-drawing-panels-ansi = ANSI
# in dialog_view, passed to row
ui-drawing-panels-projection = Projection
# in dialog_view
ui-drawing-panels-first-angle = First angle
# in dialog_view
ui-drawing-panels-third-angle = Third angle
# in dialog_view, passed to row
ui-drawing-panels-units = Units
# in dialog_view, passed to label
ui-drawing-panels-dimension-text = Dimension text
# in dialog_view
ui-drawing-panels-linear = Linear
# in dialog_view
ui-drawing-panels-angular = Angular
# in dialog_view, passed to child
ui-drawing-panels-variables-for-any-text-as-are = You can use variables in any text, as {"{"}{"{"}name{"}"}{"}"}. They are in the Variables panel.
# in dialog_view, passed to modal
ui-drawing-panels-export-drawing = Export Drawing
# in dialog_view, passed to row
ui-drawing-panels-format = Format
# in dialog_view
ui-drawing-panels-pdf = PDF
# in dialog_view
ui-drawing-panels-svg = SVG
# in dialog_view
ui-drawing-panels-dxf = DXF
# in dialog_view, passed to row
ui-drawing-panels-sheets = Sheets
# in dialog_view
ui-drawing-panels-all-count = All ({ $count })
# in dialog_view
ui-drawing-panels-this-sheet = This sheet
# in dialog_view, passed to row
ui-drawing-panels-black-on-white = Black on white
# in dialog_view, passed to row
ui-drawing-panels-text-as-outlines = Text as outlines
# in dialog_view, passed to row
ui-drawing-panels-iso-line-weights = ISO line weights
# in dialog_view, passed to format
ui-drawing-panels-one-pdf-n-page-else = one PDF, { $n } { $n ->
    [one] page
   *[other] pages
}
# in dialog_view, passed to format
ui-drawing-panels-n-svg-file-else = { $n } SVG { $n ->
    [one] file
   *[other] files
}
# in dialog_view, passed to format
ui-drawing-panels-one-dxf-n-sheet-else-side = { $n ->
    [one] one DXF
   *[other] one DXF, { $n } sheets side by side
}
# in dialog_view, on Export Drawing's ISO line weights row where the format is DXF, in the switch's place
ui-drawing-panels-each-kind-of-line-on-its-layer = Puts each kind of line on its own layer
# in dialog_view, passed to child
ui-drawing-panels-writes-what-in-dir-or = Saves { $what } in { $dir }. Use Save As… to choose another folder.
# in dialog_view, passed to child
ui-drawing-panels-writing = Writing…
# in dialog_view, passed to child
ui-drawing-panels-written-w = Written: { $w }
# in dialog_view, passed to row
ui-drawing-panels-title = Title
# in dialog_view, passed to Some
ui-drawing-panels-what-it-is-for-as-new = What the template is for. Shown in New Drawing and Sheet Template….
# in dialog_view, passed to child
ui-drawing-panels-its-standard-units-dimension-text-styles = The standard, units, dimension text, styles and variables are set in Drawing Properties…. New drawings made from this template use them.
# in dialog_view, passed to unwrap_or
ui-drawing-panels-your-organisation = your organisation
# in dialog_view, passed to modal
ui-drawing-panels-save-revision = Save Revision
# in dialog_view, passed to child
ui-drawing-panels-save-name-as-revision-next-for = Save { $name } as revision { $next } for { $org }?
# in dialog_view, passed to child
ui-drawing-panels-everyone-gets-it-in-new-drawing = Everyone will see this in New Drawing and Sheet Template…, and drawings that use it will show that a newer revision is available. Earlier revisions are kept.
# in sketch_dimension_rows, passed to heading
ui-drawing-panels-on-paper = On paper
# in override_rows, passed to row
ui-drawing-panels-text-before = Text before
# in override_rows, passed to row
ui-drawing-panels-text-after = Text after
# in override_rows, passed to Some
ui-drawing-panels-overridden-drawn-underlined = Overridden: drawn underlined
# in override_rows, passed to Some
ui-drawing-panels-its-text-shows-no-measured-value = The text does not show the measured value
# in override_rows, passed to row
ui-drawing-panels-override-value = Override value
# in override_rows, passed to measured
ui-drawing-panels-m-the-models = { $m } (the model's)
# in override_rows, passed to measured
ui-drawing-panels-the-models = The model's
# in dimension_rows, passed to row
ui-drawing-panels-direction = Direction
# in dimension_rows, passed to row
ui-drawing-panels-kind = Kind
# in dimension_rows, passed to opt
ui-drawing-panels-diameter-2 = Ø Diameter
# in dimension_rows, passed to opt
ui-drawing-panels-r-radius = R Radius
# in dimension_rows, passed to row
ui-drawing-panels-arrow-side = Arrow side
# in dimension_rows, passed to opt
ui-drawing-panels-near = Near
# in dimension_rows, passed to opt
ui-drawing-panels-far-side-2 = Far side
# in dimension_rows, passed to opt
ui-drawing-panels-inside = Inside
# in dimension_rows, passed to with_key
ui-drawing-panels-reflex = Reflex
# in dimension_rows, passed to map
ui-drawing-panels-shows-s = shows: { $s }
# in dimension_rows, passed to Some
ui-drawing-panels-inherited-inherited = { $inherited } (inherited)
# in dimension_rows, passed to row
ui-drawing-panels-tolerance = Tolerance
# in dimension_rows, passed to Some
ui-drawing-panels-0-1-for-or-0-1 = 0.1 for ±, or +0.1/-0.05
# in dimension_rows
ui-drawing-panels-style = Style
# in dimension_rows
ui-drawing-panels-drawing = Drawing
# in dimension_rows, passed to opt
ui-drawing-panels-parallel = Parallel
# in dimension_rows, passed to opt
ui-drawing-panels-perpendicular = Perpendicular
# in dimension_rows, passed to opt
ui-drawing-panels-inline = Inline
# in dimension_rows, passed to opt
ui-drawing-panels-offset = Offset
# in dimension_rows, passed to with_key
ui-drawing-panels-outside = Outside
# in dimension_rows, passed to else
ui-drawing-panels-mixed = Mixed
# in canvas_overlays, passed to small_button
ui-drawing-panels-re-attach = Re-attach
# in selection_panel, passed to small_button
ui-drawing-panels-re-pick = Select Again
# in anchor_name, passed to view
ui-drawing-panels-kind-in-v = { LOWER($kind) } in { $v }
# in anchor_name: an element named by its kind alone, inside a sentence ("centre of edge"). $kind: the kind, as a pick names it
ui-drawing-panels-kind-alone = { LOWER($kind) }
# in panel, passed to panel_shell
ui-drawing-panels-in-owner-what = In { $owner }{ $what }
# After a dimension style's name in the list: the drawing's default style
ui-drawing-panels-default-tag = default
# in key_row: what the key beside it does, a word a key row shows
ui-drawing-panels-key-horizontal = horizontal
# in key_row: what the key beside it does, a word a key row shows
ui-drawing-panels-key-vertical = vertical
# in key_row: what the key beside it does, a word a key row shows
ui-drawing-panels-key-aligned = aligned
# in key_row: what the key beside it does, a word a key row shows
ui-drawing-panels-key-text = text
# in key_row: what the key beside it does, a word a key row shows
ui-drawing-panels-key-arrows = arrows
# in key_row: what the key beside it does, a word a key row shows
ui-drawing-panels-key-reflex = reflex
# in key_row: what the key beside it does, a word a key row shows
ui-drawing-panels-key-move = move
# in key_row: what the key beside it does, a word a key row shows
ui-drawing-panels-key-delete = delete
# in key_row: what the key beside it does, a word a key row shows
ui-drawing-panels-key-deselect = deselect
# in key_row: what the key beside it does, a word a key row shows
ui-drawing-panels-key-duplicate = duplicate
# in key_row: what the key beside it does, a word a key row shows
ui-drawing-panels-key-close = close
# the view panel's row: which of its model's display states a view shows
ui-drawing-panels-display-state = Display state
# the first of that row's choices: $name is the model's default state now
ui-drawing-panels-name-the-default-state = { $name } (default)
# the first of that row's choices, on a view made from another
ui-drawing-panels-name-as-the-parent-view = { $name } (as parent)
# the view panel's row: which of its assembly's exploded views a view shows
ui-drawing-panels-exploded-view = Exploded view
# the first of that row's choices: no exploded view
ui-drawing-panels-assembled = Assembled
# in that row: the exploded view it shows was deleted in the assembly
ui-drawing-panels-exploded-view-deleted = Deleted from the assembly
# under that row's choices: opens the assembly with the exploded view being edited
ui-drawing-panels-edit-in-assembly = Edit in Assembly
# the view panel's switch: a line from where each part was to where it is
ui-drawing-panels-explode-lines = Explode lines
# the Styles tab: what the line style named Explode lines draws
ui-drawing-panels-exploded-views-lines = The lines of an exploded view
# The command bar's revision buttons (tab_items)
ui-drawing-panels-new-revision = New Revision
ui-drawing-panels-revision-table = Revision Table
ui-drawing-panels-revision-cloud = Revision Cloud
ui-drawing-panels-revision-mark = Revision Mark
# In a sheet template's properties: the word REV shows until the drawing is released
ui-drawing-panels-rev-in-a-draft = REV in a draft
