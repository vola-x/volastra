### Text of crates/cad-ui/src/template_views.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in row_meta
ui-template-views-revision-revision-standard-units-papers-said = Revision { $revision } · { $standard } · { $units } · { $papers_said }
# in papers_column, passed to group_heading
ui-template-views-paper = Paper
# in papers_column
ui-template-views-any-size-set-after = Any size, set after
# in papers_column, passed to group_heading
ui-template-views-orientation = Orientation
# in papers_column
ui-template-views-landscape = Landscape
# in papers_column
ui-template-views-portrait = Portrait
# in list_column, passed to input
ui-template-views-search-templates = Search templates
# in list_column
ui-template-views-no-template-has-a-paper-label = No templates have a { $paper_label } sheet.
# in list_column, passed to else
ui-template-views-nothing-matches-search-for-paper-label = No templates match “{ $search }” for { $paper_label }.
# in list_column
ui-template-views-current = Current
# in list_column
ui-template-views-rev-revision = Rev { $revision }
# in list_column
ui-template-views-yours = Yours
# in list_column, passed to child
ui-template-views-not-drawn-for-paper-label-join = No { $paper_label } sheet: { $join }
# in list_column, passed to else
ui-template-views-n-files-could-not-be-read = { $n ->
    [one] { $n } file could not be read. See Settings › Files for the reason.
   *[other] { $n } files could not be read. See Settings › Files for the reasons.
}
# in source_said
ui-template-views-built-in = Built in
# in source_said
ui-template-views-sheet-templates-name = Sheet templates/{ $name }
# in source_said
ui-template-views-organisation-revision-revision = { $organisation } · revision { $revision }
# in source_said, passed to unwrap_or
ui-template-views-your-organisation = Your organisation
# in picker_waits
ui-template-views-no-template-has-a-paper-label-2 = No templates have a { $paper_label } sheet. Choose another paper size.
# in picker_waits, passed to else
ui-template-views-nothing-matches-the-search-pick-a = Nothing was found. Choose a template.
# in new_drawing_dialog, passed to caption
ui-template-views-sheet-1 = Sheet 1
# in new_drawing_dialog, passed to caption
ui-template-views-the-first-sheet-paper-label = the first sheet, { $paper_label }
# in new_drawing_dialog, passed to caption
ui-template-views-sheet-2-on = Sheet 2 on
# in new_drawing_dialog, passed to caption
ui-template-views-following-sheets = following sheets
# in new_drawing_dialog, passed to heading
ui-template-views-settings = Settings
# in new_drawing_dialog, passed to note_box
ui-template-views-changes-to-the-master-template-do = Changes to the master template do not update the drawing after it has been created.
# in new_drawing_dialog, passed to part
ui-template-views-new-drawing-of-p = New Drawing of { $p }
# in new_drawing_dialog, passed to part
ui-template-views-new-drawing = New Drawing
# in new_drawing_dialog, passed to secondary_button
ui-template-views-show-in-finder = Show in { -files-app }
# in new_drawing_dialog, passed to primary_button_waits
ui-template-views-create-drawing = Create Drawing
# in sheet_template_dialog
ui-template-views-its-following-sheet = its following sheet
# in sheet_template_dialog
ui-template-views-its-first-sheet-it-has-no = its first sheet (there are no following sheets)
# in sheet_template_dialog
ui-template-views-its-first-sheet = its first sheet
# in sheet_template_dialog, passed to every
ui-template-views-each-sheet = Each sheet
# in sheet_template_dialog, passed to every
ui-template-views-takes-a-sheet-of-it = uses one of its sheets
# in sheet_template_dialog, passed to else
ui-template-views-takes-takes-paper-label = uses { $takes }, { $paper_label }
# in sheet_template_dialog
ui-template-views-what-changes = What changes
# in sheet_template_dialog, passed to every
ui-template-views-every-sheets-border-and-title-block = Every sheet's border and title block.
# in sheet_template_dialog, passed to else
ui-template-views-sheet-name-s-border-and-title = The border and title block of { $sheet_name }, and its paper size if you choose another.
# in sheet_template_dialog
ui-template-views-what-stays = What stays
# in sheet_template_dialog
ui-template-views-views-notes-and-dimensions-and-the = Views, notes and dimensions, and the settings and styles of the drawing.
# in sheet_template_dialog
ui-template-views-go-across = Go across
# in sheet_template_dialog
ui-template-views-kept-aside = Not shown
# in sheet_template_dialog
ui-template-views-join-no-field-of-that-name = This template does not have a field for { $join }. The values are kept with the sheet, and are shown again if you use a template that has them.
# in sheet_template_dialog, passed to heading
ui-template-views-what-is-typed-in-sheet-name = The text typed in the title block of { $sheet_name }
# in sheet_template_dialog
ui-template-views-the-first-sheet-takes-the-templates = The first sheet uses the template's first sheet, and the others use its following sheets. Paper sizes do not change.
# in sheet_template_dialog, passed to else
ui-template-views-the-first-sheet-takes-the-templates-2 = The first sheet uses the template's first sheet, and the others use its following sheets. Paper sizes do not change. { $left } { $n ->
    [one] is not changed, because { $title } does not have a sheet for its paper size.
   *[other] are not changed, because { $title } does not have a sheet for their paper sizes.
}
# in sheet_template_dialog, passed to modal
ui-template-views-sheet-template = Sheet Template
# in sheet_template_dialog, passed to child
ui-template-views-for = For
# in sheet_template_dialog
ui-template-views-every-sheet = Every Sheet
# in sheet_template_dialog, passed to else
ui-template-views-picking-another-paper-here-makes-the = If you choose another paper size here, the sheet changes to that size too.
# in sheet_template_dialog, passed to primary_button_waits
ui-template-views-use-template = Use Template
# in template_row, passed to view
ui-template-views-change-open-template-reload-show-in = Change, open, reload or show the template
# in template_row, passed to child
ui-template-views-template = Template
# in template_row
ui-template-views-reload = Reload
# in template_row
ui-template-views-locate = Locate…
# in template_row
ui-template-views-change = Change…
# in template_row
ui-template-views-the-template-was-saved-again-since = The template has been saved again since this drawing used it. The drawing uses its own copy until you reload it.
# in template_row
ui-template-views-its-file-was-not-found-where = The template's file could not be found. The drawing still uses its own copy. Use Locate… to find the file again.
# in template_row
ui-template-views-your-organisations-not-checked-while-imbrex = This is your organisation's template. { -pdm } is signed out, so it could not be checked for changes. The drawing uses its own copy.
# in template_row
ui-template-views-the-template-has-no-sheet-for = The template does not have a sheet for this paper size, so the sheet was not changed. Use Change… to choose another paper size or template.
# in mark_panel, passed to panel_shell
ui-template-views-field = Field
# in mark_panel, passed to row
ui-template-views-name = Name
# in mark_panel, passed to Some
ui-template-views-renamed-on-every-sheet = Renamed on every sheet
# in mark_panel, passed to row
ui-template-views-label = Label
# in mark_panel, passed to row
ui-template-views-default = Default
# in mark_panel, passed to Some
ui-template-views-until-a-drawing-types-over-it = Used until a value is typed in a drawing
# in mark_panel, passed to row
ui-template-views-text-height = Text height
# in mark_panel, passed to row
ui-template-views-label-height = Label height
# in mark_panel, passed to row
ui-template-views-align = Align
# in mark_panel
ui-template-views-left = Left
# in mark_panel
ui-template-views-centre = Centre
# in mark_panel
ui-template-views-right = Right
# in mark_panel, passed to child
ui-template-views-show-the-label-in-the-cells = Show the label in the corner of the cell
# in mark_panel
ui-template-views-its-name-is-what-a-drawing = A drawing uses this name to save the value typed in it.
# in mark_panel, passed to all
ui-template-views-on-all-all-sheets-one-field = On all { $all } sheets. This is one field with the same name, so renaming it changes it on every sheet.
# in mark_panel, passed to else
ui-template-views-on-n-of-all-sheets-a = On { $n } of { $all } sheets. The other sheets keep the value typed here, and show it again if they get a field with this name.
# in mark_panel, passed to panel_shell
ui-template-views-picture = Picture
# in mark_panel, passed to child
ui-template-views-keep-its-shape-in-its-box = Keep the picture's proportions
# in mark_panel, passed to small_button
ui-template-views-replace = Replace…
# in mark_panel, passed to child
ui-template-views-a-png-kept-in-the-template = A PNG picture, saved in the template and printed on every drawing that uses it.
# in mark_panel, passed to panel_shell
ui-template-views-projection-symbol = Projection Symbol
# in mark_panel, passed to child
ui-template-views-first-or-third-angle-as-each = Shows first or third angle, whichever the drawing uses, with the ISO 128 symbol.
# in template_sheet_panel, passed to panel_shell
ui-template-views-sheet-of-the-template = Sheet of the template
# in template_sheet_panel
ui-template-views-first-sheet = First sheet
# in template_sheet_panel
ui-template-views-following-sheets-2 = Following sheets
# in template_sheet_panel, passed to child
ui-template-views-a-drawings-sheet1-takes-the-first = A drawing's Sheet1 uses the first sheet; New Sheet in a drawing uses the following sheets, or the first if there are none.
# in template_sheet_panel, passed to label
ui-template-views-border = Border
# in template_sheet_panel, passed to cell
ui-template-views-top = Top
# in template_sheet_panel, passed to cell
ui-template-views-bottom = Bottom
# in template_sheet_panel, passed to child
ui-template-views-centring-marks-iso-5457 = Centring marks (ISO 5457)
# in template_sheet_panel, passed to label
ui-template-views-zones = Zones
# in template_sheet_panel, passed to child
ui-template-views-zones-in-the-margin = Zones in the margin
# in template_sheet_panel, passed to row
ui-template-views-about = About
# in template_sheet_panel, passed to row
ui-template-views-count-from = Count from
# in template_sheet_panel
ui-template-views-top-left = Top left
# in template_sheet_panel
ui-template-views-bottom-right = Bottom right
# in template_sheet_panel, passed to label
ui-template-views-on-this-sheet = On this sheet
# in template_sheet_panel
ui-template-views-picture-w-h-px = Picture · { $w } × { $h } px
# in template_sheet_panel
ui-template-views-projection-symbol-2 = Projection symbol
# in template_sheet_panel, passed to child
ui-template-views-more-sketch-and-notes = { $more }; { $sketch } and { $notes }.
# in template_sheet_panel
ui-template-views-no-fields-yet-field-on-the = There are no fields yet. Use Field on the Annotate tab to add one to a cell.
# in template_sheet_panel, passed to else
ui-template-views-field-picture-and-projection-symbol-on = Add more with Field, Picture… and Projection Symbol on the Annotate tab
# in template_sheet_panel
ui-template-views-previous-sheet = previous sheet
# in template_sheet_panel
ui-template-views-next-sheet = next sheet
# in new_sheet_panel, passed to from
ui-template-views-built-in-ansi = Built-in ANSI
# in new_sheet_panel, passed to from
ui-template-views-built-in-iso = Built-in ISO
# in new_sheet_panel, passed to from
ui-template-views-a-border-alone = A border alone
# in new_sheet_panel, passed to panel_shell
ui-template-views-new-sheet = New Sheet
# in new_sheet_panel, passed to row
ui-template-views-start-from = Start from
# in new_sheet_panel
ui-template-views-a-copy-its-title-block-keeps = This makes a copy. The title block stays in its corner, and the border and zones are redrawn for the new paper size.
# in new_sheet_panel
ui-template-views-the-built-in-border-and-zones = The built-in border and zones with a one-row title block, which you can change.
# in new_sheet_panel
ui-template-views-the-built-in-border-zones-and = The built-in border, zones and title block, which you can change.
# in new_sheet_panel, passed to from
ui-template-views-its-border-and-zones-to-draw = A border and zones. You draw the rest.
# in new_sheet_panel, passed to taken. $fit: a template sheet's paper and role ("A3 landscape · First")
ui-template-views-there-is-fit-sheet-already-ok = { $fit } sheet already exists
# in new_sheet_panel, passed to else
ui-template-views-it-has-join = Fields: { $join }.
# in new_template_dialog, passed to saving
ui-template-views-save-as-sheet-template = Save as Sheet Template
# in new_template_dialog
ui-template-views-save-sheet-template-as = Save Sheet Template As
# in new_template_dialog, passed to else
ui-template-views-new-sheet-template = New Sheet Template
# in new_template_dialog, passed to saving
ui-template-views-what-the-pickers-list-it-as = The name shown when you choose a template
# in new_template_dialog, passed to else
ui-template-views-acme = Acme
# in new_template_dialog, passed to row
ui-template-views-description = Description
# in new_template_dialog, passed to field
ui-template-views-what-it-is-for = Description
# in new_template_dialog, passed to row
ui-template-views-where = Where
# in new_template_dialog
ui-template-views-your-sheet-templates = Your sheet templates
# in new_template_dialog, passed to can_share
ui-template-views-everyone-in-org-name-can-use = Everyone in { $org_name } can use it.
# in new_template_dialog, passed to heading
ui-template-views-from-this-drawing = From this drawing
# in new_template_dialog, passed to projection
ui-template-views-first-angle = first angle
# in new_template_dialog, passed to projection
ui-template-views-third-angle = third angle
# in new_template_dialog
ui-template-views-styles = Styles
# in new_template_dialog
ui-template-views-count-for-lines-text-and-dimensions = { $count } for lines, text and dimensions
# in new_template_dialog
ui-template-views-variables = Variables
# in new_template_dialog, passed to heading
ui-template-views-its-sheets-become = What to do with the sheets
# in new_template_dialog, passed to child
ui-template-views-each-with-its-border-title-block = Includes the border, title block, and any notes and sketches that do not refer to a model. If two sheets have the same paper size, only the first is included.
# in new_template_dialog, passed to child
ui-template-views-keep-what-is-typed-in-the = Keep the text typed in the title blocks
# in new_template_dialog, passed to child
ui-template-views-off-a-drawing-from-it-starts = When off, a new drawing starts with the default value of each field.
# in new_template_dialog, passed to note_box
ui-template-views-left-out-as-a-template-has = Not included, because a template cannot contain a model: { $said }.
# in new_template_dialog, passed to note_box
ui-template-views-a-copy-of-name-as-it = Opens a copy of { $name }, as it is in its tab, in a new tab. { $name } is not changed.
# in new_template_dialog
ui-template-views-iso = ISO
# in new_template_dialog
ui-template-views-built-in-border-zones-and-title = Built in: border, zones and title block for each paper size
# in new_template_dialog
ui-template-views-ansi = ANSI
# in new_template_dialog
ui-template-views-built-in-asme-y14-1s-sheet = Built in: the sheet from ASME Y14.1, in inches
# in new_template_dialog
ui-template-views-place-a-copy-of-all-its = { $place } · A copy of all its sheets
# in new_template_dialog
ui-template-views-border-and-zones-no-title-block = border and zones, without a title block
# in new_template_dialog, passed to heading
ui-template-views-sheets-to-start-with = Sheets to start with
# in new_template_dialog, passed to child
ui-template-views-following-sheets-too = Following sheets too
# in new_template_dialog, passed to child
ui-template-views-a-second-sheet-per-paper-with = a second sheet for each paper size, with a one-row title block, for Sheet2 onwards
# in new_template_dialog, passed to note_box
ui-template-views-opens-in-a-new-tab-with = Opens in a new tab with { $n } { $n ->
    [one] sheet
   *[other] sheets
}. Draw lines with the sketch tools, add text with Note, and add fields and logos from the Annotate tab. To add more paper sizes later, use New Sheet.
# in new_template_dialog
ui-template-views-save-and-open = Save and Open
# in new_template_dialog, passed to else
ui-template-views-create-template = Create Template
# What a sheet template has on it. $n: how many notes, a number.
ui-template-views-n-notes = { $n ->
    [0] no notes
    [one] { $n } note
   *[other] { $n } notes
}
# What a sheet template has on it. $n: how many lines, a number.
ui-template-views-n-lines-in-its-sketch = { $n ->
    [0] no lines in the sketch
    [one] { $n } line in the sketch
   *[other] { $n } lines in the sketch
}
# in a template sheet's tab: which of a drawing's sheets it is drawn for, beside its paper ("A3 · first sheet")
ui-template-views-tab-first-sheet = first sheet
# As tab-first-sheet: one of the sheets after the first
ui-template-views-tab-following-sheet = following sheet
# in key_row: what the key beside it does, a word a key row shows
ui-template-views-key-delete = delete
# in key_row: what the key beside it does, a word a key row shows
ui-template-views-key-deselect = deselect
