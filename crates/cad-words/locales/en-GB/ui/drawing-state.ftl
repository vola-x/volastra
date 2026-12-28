### Text of crates/cad-ui/src/drawing_state.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in open_new_drawing, passed to Err
ui-drawing-state-open-a-part-to-make-a = Open a part to make a drawing of it
# in open_new_drawing, passed to Err
ui-drawing-state-this-assembly-has-no-components-yet = This assembly is empty. Insert some components first.
# in open_new_drawing, passed to Err
ui-drawing-state-this-part-has-no-solid-yet = This part does not contain any solid bodies yet. Make one before you draw it.
# in add_model_command, passed to Err
ui-drawing-state-open-a-drawing-first = Open a drawing first
# in add_model_command, passed to Err
ui-drawing-state-label-is-already-in-this-drawing = { $label } is already in this drawing
# in add_model_command, passed to Err
ui-drawing-state-no-part-is-open-open-or = No part is open. Open or create one first.
# in add_model_command, passed to Err
ui-drawing-state-every-open-part-is-already-in = Every open part is already in this drawing
# in add_model_to_drawing, passed to Err
ui-drawing-state-that-part-is-not-open = That part is not open
# in add_model_to_drawing, passed to Err
ui-drawing-state-this-part-has-no-body = This part does not contain any bodies
# in new_drawing_defaults, passed to unwrap_or_else
ui-drawing-state-drawing = Drawing
# in create_drawing, passed to Err
ui-drawing-state-make-drawing-starts-from-a-part = Open a part to use Make Drawing
# in create_drawing, passed to Err
ui-drawing-state-that-sheet-template-is-no-longer = That sheet template no longer exists
# in create_drawing, passed to Err
ui-drawing-state-title-has-no-paper-label-sheet = { $title } does not have a { $paper_label } sheet. Choose another paper size or template.
# in create_drawing, passed to Err
ui-drawing-state-that-part-is-no-longer-open = That part is no longer open
# in create_drawing, passed to part
ui-drawing-state-label-drawing = { $label } Drawing
# in close_drawing, passed to Err
ui-drawing-state-that-drawing-is-not-open = That drawing is not open
# in flush_drawings, passed to Failed
ui-drawing-state-keep-the-sketch-on-the-model = The sketch could not be linked to the model: { $human }
# in flush_drawings, passed to Failed
ui-drawing-state-keep-track-of-the-model-human = References could not be added: { $human }
# in flush_drawings, passed to Failed
ui-drawing-state-check-the-model-human = Check the model: { $human }
# in flush_drawings, passed to Failed
ui-drawing-state-re-attach-human = Re-attach: { $human }
# in submit_held, passed to Failed
ui-drawing-state-tidy-the-parts-references-human = The part's references could not be cleaned up: { $human }
# in sheet_bodies_or
ui-drawing-state-open-the-part-to-lay-its = Open the part to show its flat pattern
# in sheet_bodies_or
ui-drawing-state-flat-pattern-lays-a-parts-sheet = Flat Pattern shows a sheet metal part flat. Draw a part first.
# in sheet_bodies_or
ui-drawing-state-no-drawing-is-open = No drawing is open
# in sheet_bodies_or
ui-drawing-state-this-drawing-shows-no-model-add = This drawing does not contain a model. Add one first.
# in sheet_bodies_or
ui-drawing-state-add-a-model-to-the-drawing = Add a model to the drawing first
# in sheet_bodies_or
ui-drawing-state-that-model-is-gone = That model no longer exists
# in sheet_bodies_or
ui-drawing-state-open-label-to-lay-its-sheet = Open { $label } to show its flat pattern
# in sheet_bodies_or
ui-drawing-state-wait-a-moment-label-s-sheet = Reading { $label }'s sheet metal from its file. Try again in a moment.
# in sheet_bodies_or
ui-drawing-state-wait-a-moment-the-parts-sheet = Reading the part's sheet metal from its file. Try again in a moment.
# in sheet_bodies_or
ui-drawing-state-label-has-no-sheet-metal-flat = { $label } does not contain sheet metal. Flat Pattern needs a body made with Base Flange.
# in sheet_bodies_or
ui-drawing-state-the-part-has-no-sheet-metal = The part does not contain sheet metal
# in drawing_command_inner, passed to Err
ui-drawing-state-nothing-to-undo = There is nothing to undo
# in drawing_command_inner, passed to Err
ui-drawing-state-nothing-to-redo = There is nothing to redo
# in drawing_command_inner, passed to Err
ui-drawing-state-select-something-to-delete = Select something to delete
# in drawing_command_inner, passed to Err
ui-drawing-state-add-a-sheet-first = Add a sheet first
# in drawing_command_inner, passed to on
ui-drawing-state-show-hidden-components = Show Hidden Components
# in drawing_command_inner, passed to else
ui-drawing-state-hide-ghosts = Hide Ghosts
# in drawing_command_inner, passed to Err
ui-drawing-state-which-view-and-component = No view or component was given
# in drawing_command_inner, passed to change
ui-drawing-state-show-name = Show { $name }
# in drawing_command_inner, passed to Err
ui-drawing-state-point-at-a-view-or-select = Point at a view, or select one, to move it
# in drawing_command_inner, passed to Err
ui-drawing-state-which-box = No selection box was given
# in drawing_command_inner, passed to Err
ui-drawing-state-which-pick = No selection was given
# in drawing_command_inner, passed to Err
ui-drawing-state-which-table-and-part = No table or part was given
# in drawing_command_inner, passed to Err
ui-drawing-state-that-table-is-gone = That table no longer exists
# in drawing_command_inner, passed to on
ui-drawing-state-expand-into-bodies = Expand into Bodies
# in drawing_command_inner: the undo step of a bill of materials' columns
ui-drawing-state-columns-of-the-bill = Bill of Materials Columns
# in drawing_command_inner: a command given without them
ui-drawing-state-which-table-and-column = Give the table and the column
# in components_of, printed in a bill of materials' Material column: the
# part is made of more than one
ui-drawing-state-several-materials = Various
# in drawing_command_inner, passed to else
ui-drawing-state-collapse-bodies = Collapse Bodies
# in drawing_command_inner, passed to Err
ui-drawing-state-that-body-is-not-sheet-metal = That body is not sheet metal
# in drawing_command_inner, passed to Err
ui-drawing-state-select-one-note-to-give-it = Select one note to add another leader to it
# in drawing_command_inner, passed to toast
ui-drawing-state-print-failed = Print failed
# in drawing_command_inner, passed to toast
ui-drawing-state-printed-to-a-pdf = Printed to a PDF
# in drawing_command_inner, passed to toast
ui-drawing-state-export-failed = Export failed
# in drawing_command_inner, passed to Err
ui-drawing-state-nothing-to-edit-there = There is nothing to edit there
# in drawing_command_inner, passed to Err
ui-drawing-state-nothing-to-set-there = There is nothing to set there
# in drawing_command_inner, passed to Err
ui-drawing-state-select-something-to-cut = Select something to cut
# in drawing_command_inner, passed to Err
ui-drawing-state-nothing-copied-yet = Nothing has been copied yet
# in drawing_command_inner, passed to Err
ui-drawing-state-select-something-to-duplicate = Select something to duplicate
# in drawing_command_inner, passed to change
ui-drawing-state-new-style-folder = New Style Folder
# in drawing_command_inner, passed to Err
ui-drawing-state-that-has-no-name-to-change = This item does not have a name to change
# in drawing_command_inner, passed to Err
ui-drawing-state-select-something-to-rename = Select something to rename
# in drawing_command_inner, passed to Err
ui-drawing-state-select-one-thing-to-rename = Select one thing to rename
# in drawing_command_inner, passed to Err
ui-drawing-state-name-is-one-of-the-standards = { $name } is a style of the standard. You can change it but not rename it.
# in drawing_command_inner, passed to Err
ui-drawing-state-select-a-style-to-rename = Select a style to rename
# in drawing_command_inner, passed to Err
ui-drawing-state-which-row = No row was given
# in drawing_command_inner, passed to Err
ui-drawing-state-which-view = No view was given
# in drawing_command_inner, passed to Err
ui-drawing-state-select-rows-in-the-outliner-first = Select rows in the Outliner first
# in drawing_command_inner, passed to Err
ui-drawing-state-that-model-is-no-longer-in = That model is no longer in the drawing
# in drawing_command_inner
ui-drawing-state-label-no-longer-has-that-configuration = That configuration no longer exists in { $label }
# in drawing_command_inner, passed to Err
ui-drawing-state-select-a-view-first = Select a view first
# in drawing_command_inner, passed to Err
ui-drawing-state-which-folder = No folder was given
# in drawing_command_inner, passed to change
ui-drawing-state-delete-folder = Delete Folder
# in drawing_command_inner, passed to Err
ui-drawing-state-that-works-in-a-part-this = That only works in a part. This is a drawing.
# in drawing_export_save_as, passed to Err
ui-drawing-state-save-as-needs-a-path-here = Save As needs a path: {"{"}"path": "…"{"}"}
# in drawing_export_again, passed to Err
ui-drawing-state-show-the-drawing-to-export-it = Show the drawing to export it
# in export_drawing
ui-drawing-state-only-imbrex-writes-in-that-folder = Unable to export to this folder. It is reserved for { -pdm }.
# in export_drawing, passed to Err
ui-drawing-state-a-view-is-still-projecting-export = A view is still loading. Export when its lines are ready.
# in export_drawing, passed to Err
ui-drawing-state-the-export-before-is-still-being = Wait for the last export to finish
# in export_drawing, passed to Err
ui-drawing-state-there-is-no-sheet-to-export = There are no sheets to export
# in export_drawing, passed to say_status
ui-drawing-state-there-is-already-there = { $there } already exists
# in export_drawing, passed to name
ui-drawing-state-drawing-export = drawing export
# in export_drawing, passed to Err
ui-drawing-state-cannot-start-the-export-e = The export could not be started: { $e }
# in export_drawing, passed to say_status
ui-drawing-state-exporting-without-names-verb-could-not = Exported without { $names }, because { $n ->
    [one] it
   *[other] they
} could not be drawn
# in print_drawing, passed to map_err
ui-drawing-state-cannot-write-to-dir-e = Files could not be saved in { $dir }: { $e }
# in print_drawing, passed to Err
ui-drawing-state-print-needs-the-systems-print-panel = Printing needs the system's print window. Use {"{"}"path"{"}"} here to print to a PDF.
# in print_drawing, passed to Err
ui-drawing-state-a-view-is-still-projecting-print = A view is still loading. Print when its lines are ready.
# in print_drawing, passed to Err
ui-drawing-state-there-is-no-sheet-to-print = There are no sheets to print
# in print_drawing, passed to name
ui-drawing-state-drawing-print = drawing print
# in print_drawing, passed to map_err
ui-drawing-state-cannot-start-printing-e = Printing could not be started: { $e }
# in take_drawing_exports, passed to toast
ui-drawing-state-exported-n-sheets = { $n ->
    [one] Exported { $n } sheet
   *[other] Exported { $n } sheets
}
# in write_export
ui-drawing-state-count-files-in-dir = { $count } files in { $dir }
# in set_property, passed to ok_or
ui-drawing-state-drawing-set-needs-a-target = drawing.set needs a target
# in set_property, passed to ok_or
ui-drawing-state-drawing-set-needs-a-prop = drawing.set needs a prop
# in set_property, passed to ok_or
ui-drawing-state-which-view-2 = no view was given
# in set_property, passed to change
ui-drawing-state-view-properties = View Properties
# in set_property, passed to kind
ui-drawing-state-section-view-l-l = Section View { $l }-{ $l }
# in set_property, passed to kind
ui-drawing-state-detail-view-l = Detail View { $l }
# in set_property, passed to ok_or
ui-drawing-state-which-sheet = no sheet was given
# in set_property, passed to ok_or
ui-drawing-state-a-sheets-number-is-a-whole = The sheet number must be a whole number
# in set_property, passed to Err
ui-drawing-state-a-sheets-number-is-1-to = The sheet number must be from 1 to { $count }
# in set_property, passed to change
ui-drawing-state-sheet-number = Sheet Number
# in set_property, passed to ok_or
ui-drawing-state-at-is-x-y-the-sheets = at must be [x, y], the sheet's top-left corner on the canvas in mm
# in set_property, passed to change
ui-drawing-state-move-sheet = Move Sheet
# in set_property, passed to change
ui-drawing-state-sheet-properties = Sheet Properties
# in set_property, passed to ok_or
ui-drawing-state-which-dimension = no dimension was given
# in set_property, passed to change
ui-drawing-state-dimension-properties = Dimension Properties
# in set_property, passed to ok_or
ui-drawing-state-whose-sketch = whose sketch?
# in set_property, passed to Err
ui-drawing-state-the-sketch-is-not-open = the sketch is not open
# in set_property, passed to change
ui-drawing-state-dimension-direction = Dimension Direction
# in set_property, passed to change
ui-drawing-state-line-properties = Line Properties
# in set_property, passed to ok_or
ui-drawing-state-which-note = no note was given
# in set_property, passed to change
ui-drawing-state-note-properties = Note Properties
# in set_property, passed to ok_or
ui-drawing-state-which-annotation = no annotation was given
# in set_property
ui-drawing-state-new-variable = New Variable
# in set_property
ui-drawing-state-delete-variable = Delete Variable
# in set_property
ui-drawing-state-drawing-properties = Drawing Properties
# in set_property, passed to Err
ui-drawing-state-drawing-set-cannot-set-target = drawing.set cannot set { $target }
# in move_between
ui-drawing-state-it-measures-model-geometry-so-it = This measures the model, so it must stay in its view
# in move_between
ui-drawing-state-move-it-over-a-view-first = Move it over a view first
# in move_between, passed to change
ui-drawing-state-move-to-view-or-sheet = Move to View or Sheet
# in set_style, passed to ok_or
ui-drawing-state-which-style = no style was given
# in set_style, passed to change
ui-drawing-state-edit-style = Edit Style
# in new_style, passed to change
ui-drawing-state-new-style = New Style
# in duplicate_style, passed to Err
ui-drawing-state-select-a-style-to-duplicate = Select a style to duplicate
# in duplicate_style, passed to change
ui-drawing-state-duplicate-style = Duplicate Style
# in move_style, passed to Err
ui-drawing-state-name-is-one-of-the-standards-2 = { $name } is a style of the standard, so it cannot be moved
# in move_style, passed to folder_row
ui-drawing-state-move-folder = Move Folder
# in move_style, passed to else
ui-drawing-state-move-style = Move Style
# in apply_style, passed to Err
ui-drawing-state-select-something-that-takes-a-noun = Select an item that can have a { $noun }
# in apply_style, passed to change
ui-drawing-state-apply-style = Apply Style
# in delete_style, passed to Err
ui-drawing-state-select-a-style-first = Select a style first
# in delete_style, passed to Err
ui-drawing-state-name-is-one-of-the-standards-3 = { $name } is a style of the standard. You can change it but not delete it.
# in delete_style, passed to change
ui-drawing-state-delete-style = Delete Style
# in hint
ui-drawing-state-typing-inserts-a-variable-or-a = Typing: {"{"}{"{"} inserts a variable · ⌘↵ or a click finishes · Esc cancels
# in hint, passed to tool
ui-drawing-state-title-step-esc-cancels = { $title }: { $step } · Esc cancels
# in hint
ui-drawing-state-a-sheet-template-its-lines-with = A sheet template. Draw its lines with the sketch tools next to the sheet, and add text, fields, a logo and a projection symbol from the Annotate tab. When you save it, drawings that use it can reload it.
# in hint, passed to model_view
ui-drawing-state-model-view-k = Model View ({ $k })
# in hint, passed to model_view
ui-drawing-state-model-view = Model View
# in hint
ui-drawing-state-a-blank-drawing-model-view-picks = A blank drawing. Use { $model_view } to select a part and place its first view.
# in hint
ui-drawing-state-model-view-places-a-view-of = { $model_view } places one view of the part · Standard 3 View places three
# in hint, passed to String
ui-drawing-state-click-a-line-a-dimension-or = Click a line, a dimension or a note to select it. Drag a view or a sheet by its corner grip, and everything in it moves too. Drag on empty space to box-select.
# In hint: the tool's name while it asks for the part to draw
ui-drawing-state-standard-3-view = Standard 3 View
# In hint: the tool's name while it asks for the part to draw
ui-drawing-state-flat-pattern-view = Flat Pattern View
