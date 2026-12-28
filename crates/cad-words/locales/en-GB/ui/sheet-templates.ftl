### Text of crates/cad-ui/src/sheet_templates.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in builtins_shown, passed to drafting
ui-sheet-templates-iso-5457-and-7200-units-first = ISO 5457 and 7200: { $units }, first angle
# in builtins_shown, passed to drafting
ui-sheet-templates-iso-5457-and-7200-sheets-units = ISO 5457 and 7200 sheets: { $units }, third angle
# in builtins_shown, passed to drafting
ui-sheet-templates-asme-y14-1-units-projection = ASME Y14.1: { $units }, { $projection }
# in angle_said, passed to p
ui-sheet-templates-first-angle = first angle
# in angle_said, passed to p
ui-sheet-templates-third-angle = third angle
# in groups, passed to Group
ui-sheet-templates-in-this-drawing = In this drawing
# in groups, passed to Group
ui-sheet-templates-recent = Recent
# in groups, passed to Group
ui-sheet-templates-built-in = Built in
# in groups, passed to Group
ui-sheet-templates-yours = Yours
# in groups, passed to Group
ui-sheet-templates-organisation = Organisation
# in drawn, passed to make_for
ui-sheet-templates-preview = Preview
# in settings_said
ui-sheet-templates-standard = Standard
# in settings_said
ui-sheet-templates-whole-numbers = whole numbers
# in settings_said
ui-sheet-templates-units = Units
# in settings_said
ui-sheet-templates-label-to-decimals = { $label } to { $decimals }
# in settings_said
ui-sheet-templates-dimension-text = Dimension text
# in settings_said
ui-sheet-templates-styles = Styles
# in settings_said
ui-sheet-templates-styles-for-lines-text-and-dimensions = { $styles } for lines, text and dimensions
# in settings_said
ui-sheet-templates-variables = Variables
# in settings_said
ui-sheet-templates-sheets-in-it = Sheets
# in read_templates, passed to name
ui-sheet-templates-sheet-templates = sheet templates
# in open_sheet_template, passed to unwrap_or_else
ui-sheet-templates-drawing = Drawing
# in open_sheet_template, passed to Err
ui-sheet-templates-open-a-drawing-first = Open a drawing first
# in open_sheet_template, passed to Err
ui-sheet-templates-no-sheet = No sheet
# in use_sheet_template, passed to Err
ui-sheet-templates-sheet-template-is-not-open = The Sheet Template… window is not open
# in use_sheet_template, passed to Err
ui-sheet-templates-that-sheet-template-is-no-longer = That sheet template no longer exists
# in use_sheet_template, passed to change
ui-sheet-templates-sheet-template = Sheet Template
# in use_sheet_template
ui-sheet-templates-title-has-no-sheet-for-the = { $title } does not have a sheet for the paper of { $join }, so { $n ->
    [one] it was
   *[other] they were
} not changed
# in reload_sheet_template, passed to ok_or
ui-sheet-templates-this-sheet-has-no-template = This sheet does not use a template
# in reload_sheet_template, passed to Err
ui-sheet-templates-built-in-templates-have-nothing-to = Built-in templates cannot be reloaded
# in reload_sheet_template, passed to Err
ui-sheet-templates-title-is-not-found-locate-it = { $title } could not be found. Use Locate… first.
# in reload_sheet_template, passed to change
ui-sheet-templates-reload-template = Reload Template
# in reload_sheet_template, passed to say_status
ui-sheet-templates-title-reloaded = { $title } reloaded
# in locate_sheet_template, passed to Pick
ui-sheet-templates-locate = Locate
# in locate_sheet_template, passed to change
ui-sheet-templates-locate-template = Locate Template
# in locate_sheet_template, passed to say_status
ui-sheet-templates-copied-into-your-sheet-templates-folder = Copied to your Sheet templates folder as { $name }
# in open_sheet_template_menu, passed to new
ui-sheet-templates-change-sheet-template = Change Sheet Template…
# in open_sheet_template_menu, passed to new
ui-sheet-templates-open-template = Open Template
# in open_sheet_template_menu, passed to new
ui-sheet-templates-reload = Reload
# in open_sheet_template_menu, passed to new
ui-sheet-templates-show-in-finder = Show in { -files-app }
# in open_sheet_template_menu, passed to new
ui-sheet-templates-locate-2 = Locate…
# in open_sheet_template_menu, passed to new
ui-sheet-templates-new-sheet-template-from-this = New Sheet Template from This…
# in set_sheet_template_prop, passed to ok_or
ui-sheet-templates-which-sheet = no sheet was given
# in set_sheet_template_prop, passed to ok_or_else
ui-sheet-templates-no-sheet-template-key = There is no sheet template { $key }
# in set_sheet_template_prop, passed to Err
ui-sheet-templates-title-has-no-sheet-for-this = { $title } does not have a sheet for this paper
# in locate_sheet_template, passed to Err: the file picked is not a sheet
# template. $ext: a sheet template's extension, without its dot
ui-sheet-templates-pick-a-sheet-template-a-ext-file = Choose a sheet template, a .{ $ext } file
