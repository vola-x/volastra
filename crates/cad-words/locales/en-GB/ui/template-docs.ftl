### Text of crates/cad-ui/src/template_docs.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in title, passed to self
ui-template-docs-field = Field
# in title, passed to self
ui-template-docs-picture = Picture
# in title, passed to self
ui-template-docs-projection-symbol = Projection Symbol
# in place_template_mark, passed to say
ui-template-docs-too-small-click-its-boxs-two = The box is too small. Click two corners that are further apart.
# in place_template_mark, passed to FieldDef
ui-template-docs-field-2 = FIELD
# in place_template_mark, passed to kind
ui-template-docs-add-field = Add Field
# in place_template_mark, passed to kind
ui-template-docs-add-picture = Add Picture
# in place_template_mark, passed to kind
ui-template-docs-add-projection-symbol = Add Projection Symbol
# in place_template_mark, passed to blank
ui-template-docs-sheet = Sheet
# in template_editor, passed to ok_or_else
ui-template-docs-open-a-sheet-template-first = Open a sheet template first
# in template_command, passed to Err
ui-template-docs-open-a-drawing-to-make-a = Open a drawing to make a template from it
# in template_command, passed to Err
ui-template-docs-this-is-a-template-already-new = This is already a template. To make another from it, use New Sheet Template….
# in template_command, passed to Err
ui-template-docs-that-picture-could-not-be-read = That picture could not be read: { $e }
# in template_command, passed to Pick
ui-template-docs-choose-picture = Choose Picture
# in template_command, passed to say_status
ui-template-docs-reading-the-sheet-templates-folder = Reading the Sheet templates folder…
# in template_command, passed to Err
ui-template-docs-which-template = No template was given
# in template_command, passed to Err
ui-template-docs-no-sheet-template-key = There is no sheet template { $key }
# in template_command, passed to Err
ui-template-docs-only-the-organisations-are-deleted-here = Only the organisation's templates can be deleted here
# in template_command, passed to Err
ui-template-docs-only-an-admin-deletes-the-organisations = Only an admin can delete the organisation's sheet templates
# in add_template_sheet, passed to change
ui-template-docs-new-sheet = New Sheet
# in set_template_sheet, passed to ok_or
ui-template-docs-which-sheet = no sheet was given
# in set_template_sheet, passed to ok_or
ui-template-docs-which-setting = no setting was given
# in set_template_sheet, passed to ok_or
ui-template-docs-that-sheet-is-gone = That sheet no longer exists
# in set_template_sheet, passed to ok_or
ui-template-docs-which-paper = No paper size was given
# in set_template_sheet, passed to Err. $fit: a template sheet's paper and role ("A3 landscape · First")
ui-template-docs-there-is-fit-sheet-already = { $fit } sheet already exists
# in set_template_sheet, passed to change
ui-template-docs-sheet-properties = Sheet Properties
# in set_template_mark, passed to ok_or
ui-template-docs-which-mark = no mark was given
# in set_template_mark, passed to change
ui-template-docs-edit-sheet-template = Edit Sheet Template
# in replace_picture, passed to change
ui-template-docs-replace-picture = Replace Picture
# in open_template, passed to ok_or
ui-template-docs-open-a-drawing-first = Open a drawing first
# in open_template, passed to ok_or
ui-template-docs-this-sheet-has-no-template = This sheet does not use a template
# in open_template, passed to ok_or_else
ui-template-docs-title-is-not-found-locate-it = { $title } could not be found. Use Locate… first.
# in save_template_doc, passed to Err
ui-template-docs-that-template-is-not-open = That template is not open
# in save_template_doc, passed to Err
ui-template-docs-that-is-not-a-template = This is not a template
# in save_template_doc, passed to ok_or
ui-template-docs-it-has-no-file = This has never been saved to a file
# in share_template_ok, passed to Err
ui-template-docs-open-the-template-first = Open the template first
# in share_template_ok, passed to Err
ui-template-docs-that-template-is-not-the-organisations = That template does not belong to the organisation
# in template_saved, passed to say_status
ui-template-docs-saved-title = Saved { $title }
# in share_template
ui-template-docs-sign-in-to-imbrex-to-save = Sign in to { -pdm } to save your organisation's templates
# in share_template
ui-template-docs-title-is-revision-revision-in-org = { $title } is revision { $revision } in { $org }
# in reveal_template, passed to Err
ui-template-docs-this-template-is-not-a-file = This template is not a file
# in copy_template_to_mine, passed to ok_or
ui-template-docs-built-in-templates-are-on-every = Built-in templates are already on every computer
# in copy_template_to_mine, passed to say_status
ui-template-docs-name-is-in-your-sheet-templates = { $name } was added to your sheet templates
# in delete_shared_template_now
ui-template-docs-sign-in-to-imbrex-first = Sign in to { -pdm } first
# in open_template_save_as, passed to ok_or
ui-template-docs-that-is-not-a-templates-tab = That tab does not contain a template
# in new_template_waits, passed to Some
ui-template-docs-only-an-admin-saves-the-organisations = Only an admin can save the organisation's sheet templates
# in new_template_waits, passed to Some
ui-template-docs-there-is-one-called-name-already = { $name } already exists
# in new_template_waits, passed to Some
ui-template-docs-pick-a-paper-to-begin-with = Choose a paper size
# in new_template_made, passed to ok_or
ui-template-docs-nothing-to-make = There is nothing to create
# in new_template_made, passed to Err
ui-template-docs-it-needs-a-name = Type a name
# in new_template_made, passed to ok_or
ui-template-docs-that-template-is-closed = That template is closed
# in new_template_made, passed to ok_or
ui-template-docs-that-drawing-is-closed = That drawing is closed
# in new_template_made, passed to ok_or
ui-template-docs-that-template-is-gone = That template no longer exists
# in create_template, passed to say_status
ui-template-docs-left-out-as-they-name-a = Not included, because they refer to a model: { $said }
