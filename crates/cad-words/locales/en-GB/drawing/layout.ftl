### Text of crates/cad-drawing/src/layout.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in sheet_resolver, passed to new
drawing-layout-system = System
# in sheet_resolver, passed to text
drawing-layout-today-yyyy-mm-dd = today, YYYY-MM-DD
# in sheet_resolver, passed to text
drawing-layout-now-hh-mm = now, HH:MM
# in sheet_resolver, passed to text
drawing-layout-the-drawings-file-name = the drawing's file name
# in no_model_scope, passed to new
drawing-layout-model = Model
# in no_model_scope, passed to text
drawing-layout-the-parts-name-no-part-yet = the part's name (no part yet)
# in no_model_scope, passed to text
drawing-layout-part-property-no-part-yet = part property (no part yet)
# in drawing_scope, passed to new
drawing-layout-drawing = Drawing
# in drawing_scope, passed to text
drawing-layout-the-drawings-units = the drawing's units
# in drawing_scope, passed to text
drawing-layout-projection-angle = projection angle
# in drawing_scope, passed to text
drawing-layout-the-drawings-name = the drawing's name
# in drawing_scope: the variable a title block's REV follows
drawing-layout-the-drawings-revision = the drawing's revision
# in model_scope, passed to text
drawing-layout-the-parts-name = the part's name
# in model_scope, passed to text
drawing-layout-part-property-not-set = part property, not set
# in model_scope, passed to user
drawing-layout-part-property = part property
# in sheet_scope, passed to number
drawing-layout-this-sheets-number = this sheet's number
# in sheet_scope, passed to number
drawing-layout-how-many-sheets = how many sheets
# in sheet_scope, passed to text
drawing-layout-the-sheets-scale = the sheet's scale
# in sheet_scope, passed to text
drawing-layout-this-sheets-name = this sheet's name
# in sheet_scope, passed to user
drawing-layout-title-block-label = title block: { $label }
# in view_scope, passed to text
drawing-layout-this-views-name = this view's name
# in view_scope, passed to text
drawing-layout-this-views-scale = this view's scale
# in view_scope, passed to text
drawing-layout-section-or-detail-letter = section or detail letter
# in dimension_text, passed to new
drawing-layout-dimension = Dimension
# in dimension_text, passed to value
drawing-layout-the-measured-value = the measured value
# in dimension_text, passed to text
drawing-layout-its-unit = its unit
# in format
drawing-layout-the-formats-text-text-p = The format's text { $text }: { $p }
# in annotation, passed to Some
drawing-layout-n-part-else = { $n } { $n ->
    [one] part
   *[other] parts
}
# in annotation, passed to Some
drawing-layout-count-bend-else = { $count } { $count ->
    [one] bend
   *[other] bends
}
# in annotation: the names a note on a hole may use, as a group in the list of names
drawing-layout-hole = Hole
# in annotation: what the name hole_callout fills in, in the list of names
drawing-layout-its-callout = Size, depth and number of the holes, as set in the Hole Wizard
